//! The judge's sources (`corpus/judge/mermaid`): flowcharts, sequence, class, state
//! and ER diagrams with the structure upstream Mermaid extracts from each
//! (`expected/`), and the
//! sources that must be refused with the kind and line each must name
//! (`refusals.json`).

use crate::structure::{Diagram, ErrorKind};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Flowchart,
    Sequence,
    Class,
    State,
    Er,
}

impl Kind {
    /// The folder of the accepted sources of this type.
    pub fn folder(self) -> &'static str {
        match self {
            Kind::Flowchart => "flowchart",
            Kind::Sequence => "sequence",
            Kind::Class => "class",
            Kind::State => "state",
            Kind::Er => "er",
        }
    }

    /// What the name of a refused source of this type holds (`no-fc-...`).
    pub fn mark(self) -> &'static str {
        match self {
            Kind::Flowchart => "-fc-",
            Kind::Sequence => "-sq-",
            Kind::Class => "-cl-",
            Kind::State => "-st-",
            Kind::Er => "-er-",
        }
    }

    pub const ALL: [Kind; 5] = [
        Kind::Flowchart,
        Kind::Sequence,
        Kind::Class,
        Kind::State,
        Kind::Er,
    ];
}

pub struct Accepted {
    pub name: String,
    pub kind: Kind,
    pub path: PathBuf,
    pub text: String,
    /// What upstream Mermaid 13.0.0 extracts, in the contract's form.
    pub expected: serde_json::Value,
    pub structure: Diagram,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expect {
    pub kind: ErrorKind,
    /// The lines an error may name: the line of the first thing that is wrong, and
    /// where the contract allows more than one reading, each.
    pub lines: Vec<u64>,
}

pub struct Refused {
    pub name: String,
    pub path: PathBuf,
    pub text: String,
    pub expect: Expect,
}

/// What upstream made of a must-refuse source (`expected/upstream-refusals.json`).
#[derive(Clone, Debug, Deserialize)]
pub struct Upstream {
    pub refused: bool,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub line: Option<u64>,
}

/// A source for the live-block cases (`live/`): accepted (`lv-*`) or refused (`lr-*`).
pub struct Live {
    pub name: String,
    pub text: String,
    pub refused: bool,
}

pub struct Corpus {
    pub dir: PathBuf,
    pub live: Vec<Live>,
    pub accepted: Vec<Accepted>,
    pub refused: Vec<Refused>,
    pub upstream: BTreeMap<String, Upstream>,
    /// The sources upstream cannot be the oracle of, each with why
    /// (`contract-only.json`): the contract accepts or refuses them and upstream
    /// 13.0.0 does otherwise.
    pub contract_only: BTreeMap<String, String>,
    /// Where upstream and the contract part on an accepted source
    /// (`expected/upstream-differences.json`).
    pub differences: BTreeMap<String, Vec<String>>,
}

fn sources(dir: &Path) -> Result<Vec<(String, PathBuf, String)>, String> {
    let mut out = Vec::new();
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().and_then(|e| e.to_str()) != Some("mmd") {
            continue;
        }
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_owned();
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        out.push((name, path, text));
    }
    out.sort();
    Ok(out)
}

impl Corpus {
    pub fn load(dir: &Path) -> Result<Corpus, String> {
        let read =
            |p: PathBuf| std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()));
        let mut accepted = Vec::new();
        for kind in Kind::ALL {
            for (name, path, text) in sources(&dir.join(kind.folder()))? {
                let at = dir.join("expected").join(format!("{name}.json"));
                let json = read(at.clone())?;
                let expected: serde_json::Value =
                    serde_json::from_str(&json).map_err(|e| format!("{}: {e}", at.display()))?;
                let structure: Diagram = serde_json::from_value(expected.clone())
                    .map_err(|e| format!("{}: not the contract's form: {e}", at.display()))?;
                let agrees = matches!(
                    (&structure, kind),
                    (Diagram::Flowchart(_), Kind::Flowchart)
                        | (Diagram::Sequence(_), Kind::Sequence)
                        | (Diagram::Class(_), Kind::Class)
                        | (Diagram::State(_), Kind::State)
                        | (Diagram::Er(_), Kind::Er)
                );
                if !agrees {
                    return Err(format!("{}: the wrong diagram type", at.display()));
                }
                accepted.push(Accepted {
                    name,
                    kind,
                    path,
                    text,
                    expected,
                    structure,
                });
            }
        }
        let manifest = dir.join("refusals.json");
        let mut expects: BTreeMap<String, Expect> = serde_json::from_str(&read(manifest.clone())?)
            .map_err(|e| format!("{}: {e}", manifest.display()))?;
        let mut refused = Vec::new();
        for sub in ["invalid", "unsupported"] {
            for (name, path, text) in sources(&dir.join(sub))? {
                let expect = expects
                    .remove(&name)
                    .ok_or_else(|| format!("{name} is not in refusals.json"))?;
                let kind = if sub == "invalid" {
                    ErrorKind::Parse
                } else {
                    ErrorKind::Unsupported
                };
                if expect.kind != kind || expect.lines.is_empty() {
                    return Err(format!("{name}: refusals.json and its directory disagree"));
                }
                refused.push(Refused {
                    name,
                    path,
                    text,
                    expect,
                });
            }
        }
        if let Some(name) = expects.keys().next() {
            return Err(format!("refusals.json names {name}, which has no source"));
        }
        let at = dir.join("expected").join("upstream-refusals.json");
        let upstream = serde_json::from_str(&read(at.clone())?)
            .map_err(|e| format!("{}: {e}", at.display()))?;
        let live = sources(&dir.join("live"))?
            .into_iter()
            .map(|(name, _, text)| Live {
                refused: name.starts_with("lr-"),
                name,
                text,
            })
            .collect();
        let at = dir.join("contract-only.json");
        let contract_only: BTreeMap<String, String> = serde_json::from_str(&read(at.clone())?)
            .map_err(|e| format!("{}: {e}", at.display()))?;
        if let Some(name) = contract_only.keys().find(|n| {
            !accepted.iter().any(|a| &a.name == *n) && !refused.iter().any(|r| &r.name == *n)
        }) {
            return Err(format!(
                "contract-only.json names {name}, which has no source"
            ));
        }
        let at = dir.join("expected").join("upstream-differences.json");
        let differences: BTreeMap<String, Vec<String>> =
            serde_json::from_str(&read(at.clone())?)
                .map_err(|e| format!("{}: {e}", at.display()))?;
        Ok(Corpus {
            contract_only,
            differences,
            dir: dir.to_owned(),
            live,
            accepted,
            refused,
            upstream,
        })
    }
}
