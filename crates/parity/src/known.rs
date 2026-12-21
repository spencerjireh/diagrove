//! The committed list of pages known to fail the strict diff
//! (docs/specs/12-evals.md, "Known failures").
//!
//! A gated tier is green when exactly the listed pages fail: a failure that is not
//! listed is a regression, and a listed page that passes must be taken off the list
//! in the same change, so the list can only shrink on purpose.

use std::collections::BTreeMap;

use crate::report::{Report, Status};

pub const HEADER: &str = "tier\tcase\treason";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KnownFailures {
    /// `(tier, case)` to the reason recorded when it was listed.
    entries: BTreeMap<(String, String), String>,
}

/// How a run of one tier compares with the list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KnownCheck {
    /// Pages that fail and are not listed.
    pub regressions: Vec<String>,
    /// Listed pages that now pass.
    pub fixed: Vec<String>,
    /// Listed pages that the run did not contain.
    pub missing: Vec<String>,
    /// Listed pages that fail, as expected.
    pub expected: usize,
}

impl KnownCheck {
    pub fn ok(&self) -> bool {
        self.regressions.is_empty() && self.fixed.is_empty() && self.missing.is_empty()
    }
}

impl KnownFailures {
    /// Parses the tab-separated list. Blank lines and lines starting with `#` are
    /// skipped; the header line is optional.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut entries = BTreeMap::new();
        for (number, line) in text.lines().enumerate() {
            let line = line.trim_end_matches('\r');
            if line.trim().is_empty() || line.starts_with('#') || line == HEADER {
                continue;
            }
            let mut fields = line.splitn(3, '\t');
            match (fields.next(), fields.next()) {
                (Some(tier), Some(case)) if !tier.is_empty() && !case.is_empty() => {
                    let reason = fields.next().unwrap_or("").to_owned();
                    entries.insert((tier.to_owned(), case.to_owned()), reason);
                }
                _ => {
                    return Err(format!(
                        "line {}: expected tier, case and reason separated by tabs",
                        number + 1
                    ))
                }
            }
        }
        Ok(Self { entries })
    }

    pub fn to_tsv(&self) -> String {
        let mut out = format!("{HEADER}\n");
        for ((tier, case), reason) in &self.entries {
            out.push_str(&format!(
                "{tier}\t{case}\t{}\n",
                reason.replace(['\t', '\n'], " ")
            ));
        }
        out
    }

    pub fn contains(&self, tier: &str, case: &str) -> bool {
        self.entries
            .contains_key(&(tier.to_owned(), case.to_owned()))
    }

    /// Number of pages listed for `tier`.
    pub fn count(&self, tier: &str) -> usize {
        self.entries.keys().filter(|(t, _)| t == tier).count()
    }

    /// Replaces the entries of `tier` with the pages that fail in `report`.
    pub fn replace_tier(&mut self, tier: &str, report: &Report) {
        self.entries.retain(|(t, _), _| t != tier);
        for case in &report.cases {
            if matches!(case.status, Status::Fail | Status::Error) {
                self.entries.insert(
                    (tier.to_owned(), case.name.clone()),
                    case.reason.clone().unwrap_or_default(),
                );
            }
        }
    }

    pub fn check(&self, tier: &str, report: &Report) -> KnownCheck {
        let mut check = KnownCheck::default();
        for case in &report.cases {
            let listed = self.contains(tier, &case.name);
            match case.status {
                Status::Fail | Status::Error if listed => check.expected += 1,
                Status::Fail | Status::Error => check.regressions.push(case.name.clone()),
                Status::Pass if listed => check.fixed.push(case.name.clone()),
                // A listed page that lost its reference was not measured; it shows
                // up as missing below.
                Status::Pass | Status::NoReference => {}
            }
        }
        for (t, case) in self.entries.keys() {
            let measured = report
                .cases
                .iter()
                .any(|c| &c.name == case && c.status != Status::NoReference);
            if t == tier && !measured {
                check.missing.push(case.clone());
            }
        }
        check
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::CaseResult;

    fn case(name: &str, status: Status) -> CaseResult {
        CaseResult {
            name: name.into(),
            file: format!("{name}.drawio"),
            page: 1,
            pages: 1,
            page_name: String::new(),
            status,
            reason: Some("why".into()),
            legacy_pass: true,
            fraction: 0.0,
            largest_cluster: 0,
            score: 0.5,
            shape_score: 0.5,
            text_score: None,
            hard_pixels: 0,
            strict_cluster: 0,
            text_regions: 0,
            text_regions_failed: 0,
            notes: Vec::new(),
            note_counts: Vec::new(),
        }
    }

    #[test]
    fn parses_and_prints() {
        let text = "tier\tcase\treason\n# comment\nunit\ta\tfirst\n\nreal\tb\t\n";
        let known = KnownFailures::parse(text).unwrap();
        assert!(known.contains("unit", "a") && known.contains("real", "b"));
        assert!(!known.contains("real", "a"));
        assert_eq!(known.count("unit"), 1);
        assert_eq!(KnownFailures::parse(&known.to_tsv()).unwrap(), known);
        assert!(KnownFailures::parse("only-one-field\n").is_err());
    }

    #[test]
    fn exactly_the_listed_pages_may_fail() {
        let known = KnownFailures::parse("unit\tlisted\tx\nfeature\tother-tier\tx\n").unwrap();
        let green = Report {
            cases: vec![case("listed", Status::Fail), case("fine", Status::Pass)],
        };
        let check = known.check("unit", &green);
        assert!(check.ok());
        assert_eq!(check.expected, 1);

        let regression = Report {
            cases: vec![case("listed", Status::Fail), case("fine", Status::Error)],
        };
        let check = known.check("unit", &regression);
        assert_eq!(check.regressions, ["fine"]);
        assert!(!check.ok());

        let fixed = Report {
            cases: vec![case("listed", Status::Pass), case("fine", Status::Pass)],
        };
        let check = known.check("unit", &fixed);
        assert_eq!(check.fixed, ["listed"]);
        assert!(!check.ok());

        let gone = Report {
            cases: vec![case("fine", Status::Pass)],
        };
        let check = known.check("unit", &gone);
        assert_eq!(check.missing, ["listed"]);
        assert!(!check.ok());
    }

    #[test]
    fn a_tier_can_be_rewritten_from_a_run() {
        let mut known = KnownFailures::parse("unit\told\tx\nreal\tkept\tx\n").unwrap();
        let report = Report {
            cases: vec![case("new", Status::Fail), case("fine", Status::Pass)],
        };
        known.replace_tier("unit", &report);
        assert!(known.contains("unit", "new") && known.contains("real", "kept"));
        assert!(!known.contains("unit", "old"));
        assert!(known.check("unit", &report).ok());
    }
}
