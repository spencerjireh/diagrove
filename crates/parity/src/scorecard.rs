//! The scorecard (docs/specs/12-evals.md): per-tier results, feature coverage and
//! their history, as data plus JSON, TSV and HTML output. Running the tiers and
//! reading files is the caller's job; everything here is pure.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use crate::report::{escape_html, json_string};
use crate::roundtrip::{Run, Tally};

/// A feature of the file format: its kind and its name within the kind.
pub type FeatureKey = (String, String);

/// Feature kinds, as used in `eval/features.tsv` and `eval/census.tsv`.
pub const KINDS: [&str; 5] = ["shape", "style-key", "edge-style", "perimeter", "marker"];

/// Tiers whose files each isolate a feature.
pub const ISOLATING_TIERS: [&str; 2] = ["unit", "judge"];
/// Tiers held to the known-failures list: the ones committed to the repository
/// whose files the builders may see.
pub const GATED_TIERS: [&str; 3] = ["unit", "feature", "real"];
/// Tiers of whole diagrams, where a feature is seen in use.
pub const WILD_TIERS: [&str; 2] = ["real", "external"];

fn rows<'a>(
    text: &'a str,
    header: &str,
    columns: usize,
) -> impl Iterator<Item = Result<Vec<&'a str>, String>> + 'a {
    let header = header.to_owned();
    text.lines()
        .enumerate()
        .filter(move |(_, line)| {
            let line = line.trim_end_matches('\r');
            !line.trim().is_empty() && !line.starts_with('#') && line != header
        })
        .map(move |(number, line)| {
            let fields: Vec<&str> = line.trim_end_matches('\r').split('\t').collect();
            if fields.len() < columns || fields[0].is_empty() || fields[1].is_empty() {
                Err(format!(
                    "line {}: expected {columns} tab-separated fields",
                    number + 1
                ))
            } else {
                Ok(fields)
            }
        })
}

/// Parses `eval/features.tsv` (header `kind`, `name`, `source`): the inventory of
/// draw.io's features. Returns each feature once, in file order.
pub fn parse_features(text: &str) -> Result<Vec<FeatureKey>, String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for row in rows(text, "kind\tname\tsource", 2) {
        let row = row?;
        let key = (row[0].to_owned(), row[1].to_owned());
        if seen.insert(key.clone()) {
            out.push(key);
        }
    }
    Ok(out)
}

/// How often a feature occurs in the external corpus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frequency {
    pub files: u64,
    pub pages: u64,
    pub cells: u64,
}

/// Parses `eval/census.tsv` (header `kind`, `name`, `files`, `pages`, `cells`).
pub fn parse_census(text: &str) -> Result<BTreeMap<FeatureKey, Frequency>, String> {
    let mut out = BTreeMap::new();
    for row in rows(text, "kind\tname\tfiles\tpages\tcells", 5) {
        let row = row?;
        let number = |s: &str| {
            s.trim()
                .parse::<u64>()
                .map_err(|_| format!("census: {s:?} is not a count"))
        };
        out.insert(
            (row[0].to_owned(), row[1].to_owned()),
            Frequency {
                files: number(row[2])?,
                pages: number(row[3])?,
                cells: number(row[4])?,
            },
        );
    }
    Ok(out)
}

/// Parses a tier's optional `isolates.tsv` (header `kind`, `name`, `file`): which
/// file of the tier isolates which feature, stated by whoever wrote the files.
pub fn parse_isolates(text: &str) -> Result<Vec<(FeatureKey, String)>, String> {
    rows(text, "kind\tname\tfile", 3)
        .map(|row| row.map(|r| ((r[0].to_owned(), r[1].to_owned()), r[2].to_owned())))
        .collect()
}

/// One measured page and the features its cells use.
#[derive(Clone, Debug, PartialEq)]
pub struct PageUse {
    pub tier: String,
    /// The file's path below the tier directory.
    pub file: String,
    /// Whether the page passes the strict diff. Pages without a reference or that
    /// could not be rendered do not pass.
    pub pass: bool,
    /// Feature to the number of cells on the page that use it.
    pub features: BTreeMap<FeatureKey, u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FeatureRow {
    pub kind: String,
    pub name: String,
    pub in_inventory: bool,
    /// Cells using the feature: from the census when there is one, otherwise
    /// counted over this run's real and external pages.
    pub weight: u64,
    /// Files that isolate the feature, as `tier/file`.
    pub isolating: Vec<String>,
    /// The isolating files whose every page passes.
    pub isolating_pass: Vec<String>,
    /// Real and external pages that use the feature, and how many of them pass.
    pub wild_pages: usize,
    pub wild_pass: usize,
}

impl FeatureRow {
    /// The coverage rule: an isolating file passes and a real or external page
    /// using the feature passes.
    pub fn covered(&self) -> bool {
        !self.isolating_pass.is_empty() && self.wild_pass > 0
    }

    pub fn state(&self) -> &'static str {
        match (
            self.covered(),
            !self.isolating_pass.is_empty(),
            self.wild_pass > 0,
        ) {
            (true, _, _) => "covered",
            (_, true, _) => "isolated only",
            (_, _, true) => "in use only",
            _ if self.isolating.is_empty() && self.wild_pages == 0 => "untested",
            _ => "failing",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct KindCoverage {
    pub kind: String,
    pub total: usize,
    pub covered: usize,
    pub weight: u64,
    pub covered_weight: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Coverage {
    /// Every feature of the inventory, plus any seen in the census or in a real
    /// or external page. Heaviest first.
    pub rows: Vec<FeatureRow>,
    pub has_inventory: bool,
    pub has_census: bool,
    /// Whether any tier stated its isolating files in an `isolates.tsv`.
    pub explicit_isolation: bool,
    pub by_kind: Vec<KindCoverage>,
}

impl Coverage {
    pub fn total(&self) -> usize {
        self.rows.len()
    }

    pub fn covered(&self) -> usize {
        self.rows.iter().filter(|r| r.covered()).count()
    }

    pub fn weight(&self) -> u64 {
        self.rows.iter().map(|r| r.weight).sum()
    }

    pub fn covered_weight(&self) -> u64 {
        self.rows
            .iter()
            .filter(|r| r.covered())
            .map(|r| r.weight)
            .sum()
    }

    /// Features seen in use that the inventory does not list.
    pub fn outside_inventory(&self) -> usize {
        self.rows.iter().filter(|r| !r.in_inventory).count()
    }

    pub fn fraction(&self) -> Option<f64> {
        (self.total() > 0).then(|| self.covered() as f64 / self.total() as f64)
    }

    pub fn weighted_fraction(&self) -> Option<f64> {
        (self.weight() > 0).then(|| self.covered_weight() as f64 / self.weight() as f64)
    }
}

/// Which files isolate which features.
///
/// A tier that ships an `isolates.tsv` is taken at its word (`explicit`, as
/// `(tier, feature, file)`). For any other isolating tier it is inferred: a file
/// isolates, within each kind, the feature it uses that the fewest files of its
/// tier use (ties included), unless more than half of the tier's files use that
/// feature. Boilerplate that most files carry is then never "isolated" by a file
/// that is about something else. The price: a feature most files of a tier use,
/// such as the default arrowhead, needs an `isolates.tsv` entry to count.
fn isolating_files(
    pages: &[PageUse],
    explicit: &[(String, FeatureKey, String)],
) -> BTreeMap<FeatureKey, BTreeSet<(String, String)>> {
    let mut out: BTreeMap<FeatureKey, BTreeSet<(String, String)>> = BTreeMap::new();
    let explicit_tiers: BTreeSet<&str> = explicit.iter().map(|(t, _, _)| t.as_str()).collect();
    for (tier, key, file) in explicit {
        out.entry(key.clone())
            .or_default()
            .insert((tier.clone(), file.clone()));
    }
    for tier in ISOLATING_TIERS {
        if explicit_tiers.contains(tier) {
            continue;
        }
        // Features per file (over all its pages), then files per feature.
        let mut files: BTreeMap<&str, BTreeSet<&FeatureKey>> = BTreeMap::new();
        for page in pages.iter().filter(|p| p.tier == tier) {
            files
                .entry(page.file.as_str())
                .or_default()
                .extend(page.features.keys());
        }
        let mut count: BTreeMap<&FeatureKey, usize> = BTreeMap::new();
        for features in files.values() {
            for key in features {
                *count.entry(key).or_default() += 1;
            }
        }
        for (file, features) in &files {
            for kind in KINDS {
                let of_kind = || features.iter().filter(|k| k.0 == kind);
                let Some(rarest) = of_kind().map(|k| count[k]).min() else {
                    continue;
                };
                if rarest * 2 > files.len() {
                    continue;
                }
                for key in of_kind().filter(|k| count[*k] == rarest) {
                    out.entry((*key).clone())
                        .or_default()
                        .insert((tier.to_owned(), (*file).to_owned()));
                }
            }
        }
    }
    out
}

/// Applies the coverage rule to a run.
pub fn coverage(
    inventory: Option<&[FeatureKey]>,
    census: Option<&BTreeMap<FeatureKey, Frequency>>,
    pages: &[PageUse],
    explicit_isolates: &[(String, FeatureKey, String)],
) -> Coverage {
    let isolating = isolating_files(pages, explicit_isolates);
    // A file passes when it has pages and all of them pass.
    let mut file_pass: BTreeMap<(&str, &str), bool> = BTreeMap::new();
    for page in pages {
        let entry = file_pass
            .entry((page.tier.as_str(), page.file.as_str()))
            .or_insert(true);
        *entry = *entry && page.pass;
    }

    let mut universe: BTreeSet<FeatureKey> = BTreeSet::new();
    let inventory_set: BTreeSet<&FeatureKey> = inventory.unwrap_or_default().iter().collect();
    universe.extend(inventory.unwrap_or_default().iter().cloned());
    if let Some(census) = census {
        universe.extend(census.keys().cloned());
    }
    let wild = |p: &&PageUse| WILD_TIERS.contains(&p.tier.as_str());
    for page in pages.iter().filter(wild) {
        universe.extend(page.features.keys().cloned());
    }
    if inventory.is_none() {
        // Without an inventory the features under test are at least known.
        universe.extend(isolating.keys().cloned());
    }

    let mut rows: Vec<FeatureRow> = universe
        .into_iter()
        .map(|key| {
            let using: Vec<&PageUse> = pages
                .iter()
                .filter(wild)
                .filter(|p| p.features.contains_key(&key))
                .collect();
            let weight = match census {
                Some(census) => census.get(&key).map_or(0, |f| f.cells),
                None => using.iter().map(|p| p.features[&key]).sum(),
            };
            let files = isolating.get(&key);
            let label = |(tier, file): &(String, String)| format!("{tier}/{file}");
            FeatureRow {
                in_inventory: inventory.is_none() || inventory_set.contains(&key),
                weight,
                isolating: files.map_or(Vec::new(), |f| f.iter().map(label).collect()),
                isolating_pass: files.map_or(Vec::new(), |f| {
                    f.iter()
                        .filter(|(tier, file)| {
                            file_pass
                                .get(&(tier.as_str(), file.as_str()))
                                .copied()
                                .unwrap_or(false)
                        })
                        .map(label)
                        .collect()
                }),
                wild_pages: using.len(),
                wild_pass: using.iter().filter(|p| p.pass).count(),
                kind: key.0,
                name: key.1,
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        b.weight
            .cmp(&a.weight)
            .then_with(|| (&a.kind, &a.name).cmp(&(&b.kind, &b.name)))
    });

    let mut by_kind: Vec<KindCoverage> = Vec::new();
    for row in &rows {
        let index = match by_kind.iter().position(|k| k.kind == row.kind) {
            Some(i) => i,
            None => {
                by_kind.push(KindCoverage {
                    kind: row.kind.clone(),
                    ..KindCoverage::default()
                });
                by_kind.len() - 1
            }
        };
        let kind = &mut by_kind[index];
        kind.total += 1;
        kind.weight += row.weight;
        if row.covered() {
            kind.covered += 1;
            kind.covered_weight += row.weight;
        }
    }
    by_kind.sort_by(|a, b| a.kind.cmp(&b.kind));

    Coverage {
        rows,
        has_inventory: inventory.is_some(),
        has_census: census.is_some(),
        explicit_isolation: !explicit_isolates.is_empty(),
        by_kind,
    }
}

/// One tier's result in a run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TierSummary {
    pub name: String,
    pub files: usize,
    pub measured: usize,
    pub pass: usize,
    /// Pages the earlier tolerant diff passes.
    pub legacy_pass: usize,
    pub fail: usize,
    pub error: usize,
    pub no_reference: usize,
    pub mean_score: Option<f64>,
    /// Whether the tier is held to the known-failures list.
    pub gated: bool,
    /// Pages listed as known failures for the tier, and how the run compares.
    pub known_failures: usize,
    pub regressions: usize,
    pub fixed: usize,
}

/// An eval the plan specifies that cannot be run yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pending {
    pub stage: &'static str,
    pub eval: &'static str,
    pub needs: &'static str,
}

/// Evals of docs/specs/12-evals.md that this command does not measure.
pub const PENDING: &[Pending] = &[
    Pending {
        stage: "Viewer",
        eval: "Crash and hang gate over the external corpus",
        needs: "its harness reporting into the scorecard",
    },
    Pending {
        stage: "Viewer",
        eval: "Fuzzing of parsers",
        needs: "its harness reporting into the scorecard",
    },
    Pending {
        stage: "Viewer",
        eval: "Performance against baselines",
        needs: "its harness reporting into the scorecard",
    },
    Pending {
        stage: "Viewer",
        eval: "Determinism on macOS, Linux and WASM",
        needs: "its harness reporting into the scorecard",
    },
    Pending {
        stage: "Viewer",
        eval: "Interactive canvas (wgpu) against the CPU render",
        needs: "the wgpu backend",
    },
    Pending {
        stage: "Editor",
        eval: "Round trip of edited .drawio files",
        needs: "the editor's command layer and edit scripts",
    },
    Pending {
        stage: "Editor",
        eval: "Edit behaviour against draw.io",
        needs: "a headless driver for the reference editor",
    },
    Pending {
        stage: "Editor",
        eval: "Interaction tests",
        needs: "the editor",
    },
    Pending {
        stage: "Editor",
        eval: "Edit and undo properties",
        needs: "the operation model",
    },
    Pending {
        stage: "Collaboration",
        eval: "CRDT convergence under simulated network faults",
        needs: "the sync crate",
    },
    Pending {
        stage: "Collaboration",
        eval: "Server load and recovery",
        needs: "the server",
    },
    Pending {
        stage: "Collaboration",
        eval: "Security of shared content",
        needs: "the server and sharing",
    },
    Pending {
        stage: "Agent API",
        eval: "Agent task evals",
        needs: "the API and MCP server",
    },
    Pending {
        stage: "Mermaid",
        eval: "Mermaid conformance",
        needs: "the Mermaid port",
    },
    Pending {
        stage: "Excalidraw",
        eval: "Excalidraw import fidelity",
        needs: "the Excalidraw importer",
    },
];

/// The round-trip eval when no converter is available to run it.
pub const ROUNDTRIP_PENDING: Pending = Pending {
    stage: "Editor",
    eval: "Round trip of unedited .drawio files",
    needs: "a converter: `diagrove convert`, or --roundtrip-converter",
};

/// The `.drawio` round trip over `corpus/judge/roundtrip` (see [`crate::roundtrip`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoundtripSummary {
    pub converter: String,
    pub files: usize,
    /// Files on which no check that ran failed.
    pub clean: usize,
    pub convert_failures: usize,
    pub xml: Tally,
    pub drawio: Tally,
    pub diagrove: Tally,
    pub idempotent: Tally,
}

impl RoundtripSummary {
    pub fn of(run: &Run) -> Self {
        Self {
            converter: run.converter.clone(),
            files: run.files.len(),
            clean: run.clean(),
            convert_failures: run.convert_failures(),
            xml: run.tally("xml"),
            drawio: run.tally("drawio"),
            diagrove: run.tally("diagrove"),
            idempotent: run.tally("idempotent"),
        }
    }

    fn checks(&self) -> [(&'static str, Tally); 4] {
        [
            ("xml", self.xml),
            ("drawio", self.drawio),
            ("diagrove", self.diagrove),
            ("idempotent", self.idempotent),
        ]
    }

    /// The numbers in one line, for the page and the terminal.
    pub fn line(&self) -> String {
        let mut out = format!(
            "{} of {} files pass every check that ran",
            self.clean, self.files
        );
        for (name, tally) in self.checks() {
            if tally.measured() == 0 {
                let _ = write!(out, "; {name} not run");
            } else {
                let _ = write!(out, "; {name} {} / {}", tally.pass, tally.measured());
            }
        }
        out
    }
}

/// The edited-document eval when no editor command is available to run it.
pub const EDITS_PENDING: Pending = Pending {
    stage: "Editor",
    eval: "Edited-document round trip against draw.io",
    needs: "an editor command: `diagrove apply`, or --edits-editor",
};

/// The edited-document round trip over `corpus/judge/edits` (see [`crate::edits`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EditsSummary {
    pub editor: String,
    pub cases: usize,
    /// Cases on which no check that ran failed.
    pub clean: usize,
    pub edit: Tally,
    pub outside: Tally,
    pub drawio: Tally,
    pub rejected: Tally,
}

impl EditsSummary {
    pub fn of(run: &crate::edits::Run) -> Self {
        Self {
            editor: run.editor.clone(),
            cases: run.cases.len(),
            clean: run.clean(),
            edit: run.tally("edit"),
            outside: run.tally("outside"),
            drawio: run.tally("drawio"),
            rejected: run.tally("rejected"),
        }
    }

    fn checks(&self) -> [(&'static str, Tally); 4] {
        [
            ("edit", self.edit),
            ("outside", self.outside),
            ("drawio", self.drawio),
            ("rejected", self.rejected),
        ]
    }

    /// The numbers in one line, for the page and the terminal.
    pub fn line(&self) -> String {
        let mut out = format!(
            "{} of {} cases pass every check that ran",
            self.clean, self.cases
        );
        for (name, tally) in self.checks() {
            if tally.measured() == 0 {
                let _ = write!(out, "; {name} not run");
            } else {
                let _ = write!(out, "; {name} {} / {}", tally.pass, tally.measured());
            }
        }
        out
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scorecard {
    /// The day of the run, `YYYY-MM-DD`.
    pub date: String,
    /// The commit measured, with `-dirty` when the tree had changes.
    pub commit: String,
    pub tiers: Vec<TierSummary>,
    pub coverage: Coverage,
    /// `None` when no converter was available.
    pub roundtrip: Option<RoundtripSummary>,
    /// `None` when no editor command was available.
    pub edits: Option<EditsSummary>,
}

fn number(value: Option<f64>) -> String {
    value.map_or("null".to_owned(), |v| format!("{v:.6}"))
}

pub fn to_json(card: &Scorecard) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{{\n  \"date\": {},\n  \"commit\": {},\n  \"tiers\": [",
        json_string(&card.date),
        json_string(&card.commit)
    );
    for (i, t) in card.tiers.iter().enumerate() {
        let _ = write!(
            out,
            "    {{\"name\": {}, \"files\": {}, \"measured\": {}, \"pass\": {}, \"legacy_pass\": {}, \"fail\": {}, \"error\": {}, \"no_reference\": {}, \"mean_score\": {}, \"gated\": {}, \"known_failures\": {}, \"regressions\": {}, \"fixed\": {}}}",
            json_string(&t.name),
            t.files,
            t.measured,
            t.pass,
            t.legacy_pass,
            t.fail,
            t.error,
            t.no_reference,
            number(t.mean_score),
            t.gated,
            t.known_failures,
            t.regressions,
            t.fixed,
        );
        out.push_str(if i + 1 < card.tiers.len() {
            ",\n"
        } else {
            "\n"
        });
    }
    let c = &card.coverage;
    let _ = writeln!(
        out,
        "  ],\n  \"coverage\": {{\n    \"inventory\": {},\n    \"census\": {},\n    \"explicit_isolation\": {},\n    \"features\": {},\n    \"covered\": {},\n    \"coverage\": {},\n    \"weight\": {},\n    \"covered_weight\": {},\n    \"weighted_coverage\": {},\n    \"outside_inventory\": {},\n    \"by_kind\": [",
        c.has_inventory,
        c.has_census,
        c.explicit_isolation,
        c.total(),
        c.covered(),
        number(c.fraction()),
        c.weight(),
        c.covered_weight(),
        number(c.weighted_fraction()),
        c.outside_inventory(),
    );
    for (i, k) in c.by_kind.iter().enumerate() {
        let _ = write!(
            out,
            "      {{\"kind\": {}, \"features\": {}, \"covered\": {}, \"weight\": {}, \"covered_weight\": {}}}",
            json_string(&k.kind),
            k.total,
            k.covered,
            k.weight,
            k.covered_weight
        );
        out.push_str(if i + 1 < c.by_kind.len() { ",\n" } else { "\n" });
    }
    out.push_str("    ]\n  },\n  \"features\": [\n");
    for (i, r) in c.rows.iter().enumerate() {
        let list = |v: &[String]| {
            v.iter()
                .map(|s| json_string(s))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let _ = write!(
            out,
            "    {{\"kind\": {}, \"name\": {}, \"state\": {}, \"covered\": {}, \"in_inventory\": {}, \"weight\": {}, \"isolating\": [{}], \"isolating_pass\": [{}], \"wild_pages\": {}, \"wild_pass\": {}}}",
            json_string(&r.kind),
            json_string(&r.name),
            json_string(r.state()),
            r.covered(),
            r.in_inventory,
            r.weight,
            list(&r.isolating),
            list(&r.isolating_pass),
            r.wild_pages,
            r.wild_pass,
        );
        out.push_str(if i + 1 < c.rows.len() { ",\n" } else { "\n" });
    }
    out.push_str("  ],\n  \"roundtrip\": ");
    match &card.roundtrip {
        None => out.push_str("null"),
        Some(r) => {
            let _ = write!(
                out,
                "{{\"converter\": {}, \"files\": {}, \"clean\": {}, \"convert_failures\": {}",
                json_string(&r.converter),
                r.files,
                r.clean,
                r.convert_failures
            );
            for (name, t) in r.checks() {
                let _ = write!(
                    out,
                    ", \"{name}\": {{\"pass\": {}, \"fail\": {}, \"not_run\": {}}}",
                    t.pass, t.fail, t.not_run
                );
            }
            out.push('}');
        }
    }
    out.push_str(",\n  \"edits\": ");
    match &card.edits {
        None => out.push_str("null"),
        Some(e) => {
            let _ = write!(
                out,
                "{{\"editor\": {}, \"cases\": {}, \"clean\": {}",
                json_string(&e.editor),
                e.cases,
                e.clean
            );
            for (name, t) in e.checks() {
                let _ = write!(
                    out,
                    ", \"{name}\": {{\"pass\": {}, \"fail\": {}, \"not_run\": {}}}",
                    t.pass, t.fail, t.not_run
                );
            }
            out.push('}');
        }
    }
    let pending: Vec<&Pending> = card
        .roundtrip
        .is_none()
        .then_some(&ROUNDTRIP_PENDING)
        .into_iter()
        .chain(card.edits.is_none().then_some(&EDITS_PENDING))
        .chain(PENDING)
        .collect();
    out.push_str(",\n  \"not_measurable_yet\": [\n");
    for (i, p) in pending.iter().enumerate() {
        let _ = write!(
            out,
            "    {{\"stage\": {}, \"eval\": {}, \"needs\": {}}}",
            json_string(p.stage),
            json_string(p.eval),
            json_string(p.needs)
        );
        out.push_str(if i + 1 < pending.len() { ",\n" } else { "\n" });
    }
    out.push_str("  ]\n}\n");
    out
}

pub const HISTORY_HEADER: &str = "date\tcommit\tmetric\tvalue";

/// The run as history rows: one `date`, `commit`, `metric`, `value` line per number.
pub fn history_rows(card: &Scorecard) -> String {
    let mut out = String::new();
    let mut row = |metric: String, value: String| {
        let _ = writeln!(out, "{}\t{}\t{metric}\t{value}", card.date, card.commit);
    };
    for t in &card.tiers {
        row(format!("{}.measured", t.name), t.measured.to_string());
        row(format!("{}.pass", t.name), t.pass.to_string());
        row(format!("{}.legacy_pass", t.name), t.legacy_pass.to_string());
        row(format!("{}.error", t.name), t.error.to_string());
        if let Some(score) = t.mean_score {
            row(format!("{}.mean_score", t.name), format!("{score:.4}"));
        }
    }
    let c = &card.coverage;
    row("coverage.features".to_owned(), c.total().to_string());
    row("coverage.covered".to_owned(), c.covered().to_string());
    if let Some(f) = c.weighted_fraction() {
        row("coverage.weighted".to_owned(), format!("{f:.4}"));
    }
    if let Some(r) = &card.roundtrip {
        row("roundtrip.files".to_owned(), r.files.to_string());
        row("roundtrip.clean".to_owned(), r.clean.to_string());
        for (name, tally) in r.checks() {
            if tally.measured() > 0 {
                row(format!("roundtrip.{name}_pass"), tally.pass.to_string());
            }
        }
    }
    if let Some(e) = &card.edits {
        row("edits.cases".to_owned(), e.cases.to_string());
        row("edits.clean".to_owned(), e.clean.to_string());
        for (name, tally) in e.checks() {
            if tally.measured() > 0 {
                row(format!("edits.{name}_pass"), tally.pass.to_string());
            }
        }
    }
    out
}

/// One earlier or current run, read back from the history file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HistoryRun {
    pub date: String,
    pub commit: String,
    pub metrics: BTreeMap<String, String>,
}

/// Parses the history file into runs, oldest first. Consecutive rows with the same
/// date and commit are one run. Malformed lines are skipped.
pub fn parse_history(text: &str) -> Vec<HistoryRun> {
    let mut runs: Vec<HistoryRun> = Vec::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() != 4 || line == HISTORY_HEADER {
            continue;
        }
        let same = runs
            .last()
            .is_some_and(|r| r.date == fields[0] && r.commit == fields[1]);
        if !same {
            runs.push(HistoryRun {
                date: fields[0].to_owned(),
                commit: fields[1].to_owned(),
                metrics: BTreeMap::new(),
            });
        }
        let run = runs.last_mut().expect("a run was pushed");
        run.metrics
            .insert(fields[2].to_owned(), fields[3].to_owned());
    }
    runs
}

fn percent(value: Option<f64>) -> String {
    value.map_or("n/a".to_owned(), |v| format!("{:.1}%", v * 100.0))
}

const STYLE: &str = "body{font:14px/1.45 system-ui,sans-serif;margin:24px;color:#222;max-width:1100px}\n\
h1{font-size:22px}h2{font-size:17px;margin-top:28px}\n\
table{border-collapse:collapse;font-size:13px;margin:8px 0 16px}\n\
th,td{border:1px solid #ddd;padding:4px 9px;text-align:left;vertical-align:top}\n\
th{background:#f6f6f6}td.n,th.n{text-align:right;font-variant-numeric:tabular-nums}\n\
.covered{color:#1a7f37}.failing{color:#b42318}.partial{color:#8a6100}.untested,.pending{color:#666}\n\
.note{color:#555;font-size:13px}\n\
.wrap{max-height:520px;overflow:auto;border:1px solid #ddd}\n\
.wrap table{margin:0}\n";

/// The scorecard page. `history` is every recorded run, oldest first, the current
/// one included when it was recorded.
pub fn to_html(card: &Scorecard, history: &[HistoryRun]) -> String {
    let mut out = String::from("<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>Diagrove scorecard</title>\n<style>\n");
    out.push_str(STYLE);
    let _ = writeln!(
        out,
        "</style></head><body>\n<h1>Diagrove scorecard</h1>\n<p>{} at commit {}. Definitions: docs/specs/12-evals.md.</p>",
        escape_html(&card.date),
        escape_html(&card.commit)
    );

    out.push_str("<h2>Fidelity by tier</h2>\n<p class=\"note\">Pages passing the strict diff against real draw.io. The tolerant column is the earlier diff, kept for comparison. Score is the mean strict similarity; a page that could not be rendered counts as 0.</p>\n<table><tr><th>Tier</th><th class=\"n\">Files</th><th class=\"n\">Pages</th><th class=\"n\">Strict pass</th><th class=\"n\">Tolerant pass</th><th class=\"n\">Mean score</th><th class=\"n\">Errors</th><th class=\"n\">No reference</th><th>Known failures</th><th></th></tr>\n");
    for t in &card.tiers {
        let known = if !t.gated {
            "not gated".to_owned()
        } else {
            format!(
                "{} listed, {} new, {} fixed",
                t.known_failures, t.regressions, t.fixed
            )
        };
        let _ = writeln!(
            out,
            "<tr><td>{name}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td>{}</td><td><a href=\"{name}/gallery.html\">gallery</a></td></tr>",
            t.files,
            t.measured,
            t.pass,
            t.legacy_pass,
            t.mean_score.map_or("n/a".to_owned(), |s| format!("{s:.4}")),
            t.error,
            t.no_reference,
            escape_html(&known),
            name = escape_html(&t.name),
        );
    }
    out.push_str("</table>\n");

    let c = &card.coverage;
    out.push_str("<h2>Feature coverage</h2>\n<p class=\"note\">A feature is covered only when a file isolating it passes the strict diff and at least one real or external page using it passes. Weighted coverage counts each feature by the cells that use it.</p>\n");
    let _ = writeln!(
        out,
        "<p><b>{} of {} features covered ({})</b>; weighted by use: <b>{}</b>.</p>",
        c.covered(),
        c.total(),
        percent(c.fraction()),
        percent(c.weighted_fraction()),
    );
    out.push_str("<ul class=\"note\">");
    out.push_str(if c.has_inventory {
        "<li>Feature list: eval/features.tsv, plus any feature seen in use that it does not list.</li>"
    } else {
        "<li>No eval/features.tsv: the feature list is only what the corpus files use, so total coverage is overstated.</li>"
    });
    out.push_str(if c.has_census {
        "<li>Weights: cells in eval/census.tsv.</li>"
    } else {
        "<li>No eval/census.tsv: weights are cells counted over this run's real and external pages.</li>"
    });
    out.push_str(if c.explicit_isolation {
        "<li>Isolating files: as stated in a tier's isolates.tsv where there is one, inferred otherwise.</li>"
    } else {
        "<li>Isolating files are inferred: a unit or judge file isolates, within each kind, its feature that the fewest files of the tier use, unless most files of the tier use it.</li>"
    });
    if c.has_inventory && c.outside_inventory() > 0 {
        let _ = write!(
            out,
            "<li>{} feature(s) seen in use are not in the inventory.</li>",
            c.outside_inventory()
        );
    }
    out.push_str("</ul>\n<table><tr><th>Kind</th><th class=\"n\">Features</th><th class=\"n\">Covered</th><th class=\"n\">Coverage</th><th class=\"n\">Weighted</th></tr>\n");
    for k in &c.by_kind {
        let _ = writeln!(
            out,
            "<tr><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>",
            escape_html(&k.kind),
            k.total,
            k.covered,
            percent((k.total > 0).then_some(k.covered as f64 / k.total as f64)),
            percent((k.weight > 0).then_some(k.covered_weight as f64 / k.weight as f64)),
        );
    }
    out.push_str("</table>\n");

    out.push_str("<h2>Later-stage evals</h2>\n<table><tr><th>Stage</th><th>Eval</th><th>Status</th><th>Needs</th></tr>\n");
    match &card.roundtrip {
        Some(r) => {
            let _ = writeln!(
                out,
                "<tr><td>{}</td><td>{}</td><td>{} (<a href=\"roundtrip/report.html\">report</a>)</td><td>converter: <code>{}</code></td></tr>",
                ROUNDTRIP_PENDING.stage,
                ROUNDTRIP_PENDING.eval,
                escape_html(&r.line()),
                escape_html(&r.converter)
            );
        }
        None => {
            let _ = writeln!(
                out,
                "<tr><td>{}</td><td>{}</td><td class=\"pending\">not measurable yet</td><td>{}</td></tr>",
                ROUNDTRIP_PENDING.stage, ROUNDTRIP_PENDING.eval, ROUNDTRIP_PENDING.needs
            );
        }
    }
    match &card.edits {
        Some(e) => {
            let _ = writeln!(
                out,
                "<tr><td>{}</td><td>{}</td><td>{} (<a href=\"edits/report.html\">report</a>)</td><td>editor: <code>{}</code></td></tr>",
                EDITS_PENDING.stage,
                EDITS_PENDING.eval,
                escape_html(&e.line()),
                escape_html(&e.editor)
            );
        }
        None => {
            let _ = writeln!(
                out,
                "<tr><td>{}</td><td>{}</td><td class=\"pending\">not measurable yet</td><td>{}</td></tr>",
                EDITS_PENDING.stage, EDITS_PENDING.eval, EDITS_PENDING.needs
            );
        }
    }
    for p in PENDING {
        let _ = writeln!(
            out,
            "<tr><td>{}</td><td>{}</td><td class=\"pending\">not measurable yet</td><td>{}</td></tr>",
            p.stage, p.eval, p.needs
        );
    }
    out.push_str("</table>\n");

    if !history.is_empty() {
        let mut metrics: Vec<&str> = Vec::new();
        for run in history {
            for key in run.metrics.keys() {
                if !metrics.contains(&key.as_str()) {
                    metrics.push(key);
                }
            }
        }
        // The last eight runs, newest on the right.
        let shown = &history[history.len().saturating_sub(8)..];
        out.push_str("<h2>History</h2>\n<div class=\"wrap\"><table><tr><th>Metric</th>");
        for run in shown {
            let _ = write!(
                out,
                "<th class=\"n\">{}<br>{}</th>",
                escape_html(&run.date),
                escape_html(&run.commit)
            );
        }
        out.push_str("<th class=\"n\">Change</th></tr>\n");
        for metric in metrics {
            let _ = write!(out, "<tr><td>{}</td>", escape_html(metric));
            for run in shown {
                let _ = write!(
                    out,
                    "<td class=\"n\">{}</td>",
                    escape_html(run.metrics.get(metric).map_or("", String::as_str))
                );
            }
            let value = |run: &HistoryRun| run.metrics.get(metric)?.parse::<f64>().ok();
            let change = match shown {
                [.., before, last] => match (value(before), value(last)) {
                    (Some(a), Some(b)) if a != b => format!("{:+.4}", b - a)
                        .trim_end_matches('0')
                        .trim_end_matches('.')
                        .to_owned(),
                    _ => String::new(),
                },
                _ => String::new(),
            };
            let _ = writeln!(out, "<td class=\"n\">{change}</td></tr>");
        }
        out.push_str("</table></div>\n");
    }

    out.push_str("<h2>Features</h2>\n<p class=\"note\">Heaviest first.</p>\n<div class=\"wrap\"><table><tr><th>Kind</th><th>Feature</th><th>State</th><th class=\"n\">Weight</th><th>Isolating file passing</th><th class=\"n\">Isolating files</th><th class=\"n\">Real and external pages passing</th></tr>\n");
    for r in &c.rows {
        let class = match r.state() {
            "covered" => "covered",
            "failing" => "failing",
            "untested" => "untested",
            _ => "partial",
        };
        let _ = writeln!(
            out,
            "<tr><td>{}</td><td>{}{}</td><td class=\"{class}\">{}</td><td class=\"n\">{}</td><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{} of {}</td></tr>",
            escape_html(&r.kind),
            escape_html(&r.name),
            if r.in_inventory { "" } else { " <span class=\"note\">(not in inventory)</span>" },
            r.state(),
            r.weight,
            escape_html(r.isolating_pass.first().map_or("", String::as_str)),
            r.isolating.len(),
            r.wild_pass,
            r.wild_pages,
        );
    }
    out.push_str("</table></div>\n</body></html>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(kind: &str, name: &str) -> FeatureKey {
        (kind.to_owned(), name.to_owned())
    }

    fn page(tier: &str, file: &str, pass: bool, features: &[(&str, &str, u64)]) -> PageUse {
        PageUse {
            tier: tier.to_owned(),
            file: file.to_owned(),
            pass,
            features: features
                .iter()
                .map(|(k, n, cells)| (key(k, n), *cells))
                .collect(),
        }
    }

    const FEATURES: &str = include_str!("../tests/fixtures/features.tsv");
    const CENSUS: &str = include_str!("../tests/fixtures/census.tsv");

    fn pages() -> Vec<PageUse> {
        vec![
            // Every unit file carries the `html` key; each isolates its own shape.
            page(
                "unit",
                "ellipse.drawio",
                true,
                &[("shape", "ellipse", 1), ("style-key", "html", 1)],
            ),
            page(
                "unit",
                "rhombus.drawio",
                true,
                &[("shape", "rhombus", 1), ("style-key", "html", 1)],
            ),
            page(
                "unit",
                "cylinder.drawio",
                false,
                &[("shape", "cylinder3", 1), ("style-key", "html", 1)],
            ),
            page(
                "unit",
                "dashed.drawio",
                true,
                &[
                    ("shape", "rectangle", 1),
                    ("style-key", "html", 1),
                    ("style-key", "dashed", 1),
                ],
            ),
            page(
                "real",
                "a.drawio",
                true,
                &[
                    ("shape", "ellipse", 3),
                    ("shape", "cylinder3", 1),
                    ("style-key", "html", 4),
                ],
            ),
            page(
                "real",
                "b.drawio",
                false,
                &[("shape", "rhombus", 2), ("style-key", "dashed", 2)],
            ),
            page(
                "external",
                "c.drawio",
                false,
                &[("shape", "mxgraph.aws4.lambda", 5)],
            ),
        ]
    }

    #[test]
    fn fixtures_parse() {
        let inventory = parse_features(FEATURES).unwrap();
        assert!(inventory.contains(&key("shape", "ellipse")));
        assert!(inventory.contains(&key("marker", "classic")));
        // A repeated feature is listed once.
        assert_eq!(
            inventory
                .iter()
                .filter(|k| **k == key("shape", "ellipse"))
                .count(),
            1
        );
        let census = parse_census(CENSUS).unwrap();
        assert_eq!(
            census[&key("shape", "ellipse")],
            Frequency {
                files: 12,
                pages: 15,
                cells: 140
            }
        );
        assert!(parse_census("kind\tname\tfiles\tpages\tcells\nshape\tx\ta\t1\t1\n").is_err());
        assert!(parse_features("shape\n").is_err());
        assert_eq!(
            parse_isolates("kind\tname\tfile\nshape\tellipse\te.drawio\n").unwrap(),
            vec![(key("shape", "ellipse"), "e.drawio".to_owned())]
        );
    }

    #[test]
    fn coverage_needs_an_isolating_pass_and_a_pass_in_use() {
        let inventory = parse_features(FEATURES).unwrap();
        let census = parse_census(CENSUS).unwrap();
        let c = coverage(Some(&inventory), Some(&census), &pages(), &[]);
        let row = |kind: &str, name: &str| {
            c.rows
                .iter()
                .find(|r| r.kind == kind && r.name == name)
                .unwrap_or_else(|| panic!("no row for {kind} {name}"))
        };
        // Isolated by a passing file and used on a passing real page.
        assert_eq!(row("shape", "ellipse").state(), "covered");
        // Isolated and passing, but its only page in use fails.
        assert_eq!(row("shape", "rhombus").state(), "isolated only");
        // Used on a passing page, but its isolating file fails.
        assert_eq!(row("shape", "cylinder3").state(), "in use only");
        assert_eq!(
            row("shape", "cylinder3").isolating,
            ["unit/cylinder.drawio"]
        );
        // Carried by every unit file, so no file isolates it.
        assert!(row("style-key", "html").isolating.is_empty());
        assert_eq!(row("style-key", "html").state(), "in use only");
        // The rarest style key of its file.
        assert_eq!(row("style-key", "dashed").isolating, ["unit/dashed.drawio"]);
        assert_eq!(row("style-key", "dashed").state(), "isolated only");
        // In the inventory, never exercised.
        assert_eq!(row("marker", "classic").state(), "untested");
        // Seen in use, tested nowhere, unknown to the inventory.
        let lambda = row("shape", "mxgraph.aws4.lambda");
        assert_eq!(lambda.state(), "failing");
        assert!(!lambda.in_inventory);
        assert_eq!(c.outside_inventory(), 1);

        assert_eq!(c.covered(), 1);
        assert_eq!(c.total(), c.rows.len());
        // Weighted by census cells: ellipse carries 140 of the total.
        assert_eq!(c.covered_weight(), 140);
        let expected = 140.0 / c.weight() as f64;
        assert!((c.weighted_fraction().unwrap() - expected).abs() < 1e-12);
        // Heaviest first.
        assert!(c.rows.windows(2).all(|w| w[0].weight >= w[1].weight));
        let shapes = c.by_kind.iter().find(|k| k.kind == "shape").unwrap();
        assert_eq!((shapes.covered, shapes.covered_weight), (1, 140));
    }

    #[test]
    fn coverage_without_inventory_or_census_falls_back_to_what_was_seen() {
        let c = coverage(None, None, &pages(), &[]);
        assert!(!c.has_inventory && !c.has_census);
        let ellipse = c.rows.iter().find(|r| r.name == "ellipse").unwrap();
        // Cells counted over real and external pages.
        assert_eq!(ellipse.weight, 3);
        assert!(ellipse.in_inventory);
        assert_eq!(c.outside_inventory(), 0);
        assert_eq!(c.covered(), 1);
        // Nothing measured at all.
        let empty = coverage(None, None, &[], &[]);
        assert_eq!(empty.fraction(), None);
        assert_eq!(empty.weighted_fraction(), None);
    }

    #[test]
    fn a_stated_isolation_replaces_the_inferred_one_for_its_tier() {
        let explicit = vec![(
            "unit".to_owned(),
            key("style-key", "html"),
            "ellipse.drawio".to_owned(),
        )];
        let c = coverage(None, None, &pages(), &explicit);
        let html = c.rows.iter().find(|r| r.name == "html").unwrap();
        assert_eq!(html.state(), "covered");
        let ellipse = c.rows.iter().find(|r| r.name == "ellipse").unwrap();
        assert!(ellipse.isolating.is_empty());
        assert!(c.explicit_isolation);
    }

    #[test]
    fn a_file_passes_only_when_all_its_pages_pass() {
        let pages = vec![
            page("unit", "two.drawio", true, &[("shape", "ellipse", 1)]),
            page("unit", "two.drawio", false, &[("shape", "ellipse", 1)]),
            page("real", "a.drawio", true, &[("shape", "ellipse", 1)]),
        ];
        let c = coverage(None, None, &pages, &[]);
        assert_eq!(c.rows[0].state(), "in use only");
    }

    fn card() -> Scorecard {
        Scorecard {
            date: "2026-12-15".into(),
            commit: "abc1234".into(),
            tiers: vec![TierSummary {
                name: "unit".into(),
                files: 4,
                measured: 4,
                pass: 3,
                legacy_pass: 4,
                fail: 1,
                error: 0,
                no_reference: 0,
                mean_score: Some(0.98765),
                gated: true,
                known_failures: 1,
                regressions: 0,
                fixed: 0,
            }],
            coverage: coverage(None, None, &pages(), &[]),
            roundtrip: None,
            edits: None,
        }
    }

    #[test]
    fn edits_row_is_pending_without_an_editor_and_shows_numbers_with_one() {
        let mut card = card();
        assert!(to_json(&card).contains("\"edits\": null"));
        assert!(to_json(&card).contains("Edited-document round trip against draw.io"));
        let html = to_html(&card, &[]);
        assert!(html.contains(
            "<td>Edited-document round trip against draw.io</td><td class=\"pending\">not measurable yet</td>"
        ));
        assert!(!history_rows(&card).contains("edits"));

        let tally = |pass, fail| Tally {
            pass,
            fail,
            not_run: 0,
        };
        card.edits = Some(EditsSummary {
            editor: "diagrove apply {in} --ops {ops} -o {out}".into(),
            cases: 12,
            clean: 9,
            edit: tally(8, 2),
            outside: tally(9, 1),
            drawio: Tally {
                not_run: 12,
                ..Tally::default()
            },
            rejected: tally(2, 0),
        });
        let json = to_json(&card);
        assert!(json.contains("\"edit\": {\"pass\": 8, \"fail\": 2, \"not_run\": 0}"));
        assert!(!json.contains("Edited-document round trip against draw.io"));
        let rows = history_rows(&card);
        assert!(
            rows.contains("\tedits.cases\t12\n") && rows.contains("\tedits.rejected_pass\t2\n")
        );
        assert!(!rows.contains("edits.drawio_pass"));
        assert!(to_html(&card, &[]).contains(
            "9 of 12 cases pass every check that ran; edit 8 / 10; outside 9 / 10; drawio not run; rejected 2 / 2"
        ));
    }

    #[test]
    fn roundtrip_row_shows_numbers_when_measured() {
        let mut card = card();
        assert!(to_json(&card).contains("\"roundtrip\": null"));
        assert!(to_json(&card).contains("Round trip of unedited .drawio files"));
        assert!(!history_rows(&card).contains("roundtrip"));

        let tally = |pass, fail| Tally {
            pass,
            fail,
            not_run: 0,
        };
        card.roundtrip = Some(RoundtripSummary {
            converter: "diagrove convert {in} -o {out}".into(),
            files: 10,
            clean: 7,
            convert_failures: 0,
            xml: tally(8, 2),
            drawio: Tally {
                not_run: 10,
                ..Tally::default()
            },
            diagrove: tally(9, 1),
            idempotent: tally(10, 0),
        });
        let json = to_json(&card);
        assert!(json.contains("\"clean\": 7"));
        assert!(json.contains("\"xml\": {\"pass\": 8, \"fail\": 2, \"not_run\": 0}"));
        assert!(!json.contains("Round trip of unedited .drawio files"));
        let rows = history_rows(&card);
        assert!(rows.contains("\troundtrip.xml_pass\t8\n"));
        assert!(!rows.contains("roundtrip.drawio_pass"));
        let html = to_html(&card, &[]);
        assert!(html.contains(
            "7 of 10 files pass every check that ran; xml 8 / 10; drawio not run; diagrove 9 / 10; idempotent 10 / 10"
        ));
    }

    #[test]
    fn output_formats() {
        let card = card();
        let json = to_json(&card);
        assert!(json.contains("\"date\": \"2026-12-15\""));
        assert!(json.contains(
            "\"name\": \"unit\", \"files\": 4, \"measured\": 4, \"pass\": 3, \"legacy_pass\": 4"
        ));
        assert!(json.contains("\"state\": \"covered\""));
        assert!(json.contains("\"not_measurable_yet\""));
        assert!(json.contains("CRDT convergence under simulated network faults"));

        let rows = history_rows(&card);
        assert!(rows.contains("2026-12-15\tabc1234\tunit.pass\t3\n"));
        assert!(rows.contains("\tunit.mean_score\t0.9877\n"));
        assert!(rows.contains("\tcoverage.covered\t1\n"));

        let mut later = card.clone();
        later.commit = "def5678".into();
        later.tiers[0].pass = 4;
        let text = format!("{HISTORY_HEADER}\n{rows}{}garbage\n", history_rows(&later));
        let history = parse_history(&text);
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].metrics["unit.pass"], "3");
        assert_eq!(history[1].commit, "def5678");

        let html = to_html(&later, &history);
        assert!(html.contains("<a href=\"unit/gallery.html\">gallery</a>"));
        assert!(html.contains("not measurable yet"));
        assert!(html.contains("No eval/features.tsv"));
        // The change column compares the last two runs.
        assert!(html.contains("<td class=\"n\">+1</td>"));
        assert!(html.contains("1 listed, 0 new, 0 fixed"));
    }
}
