//! What every source shares (06, "Source"): front matter, directives and comments are
//! left out and the first line that remains names the type.

use super::fault::Faulty;
use crate::structure::ErrorKind;

#[derive(Clone, Debug, PartialEq)]
pub struct Refused {
    pub kind: ErrorKind,
    pub line: usize,
    pub message: String,
}

impl Refused {
    pub fn parse(line: usize, message: impl Into<String>) -> Self {
        Refused {
            kind: ErrorKind::Parse,
            line,
            message: message.into(),
        }
    }

    pub fn unsupported(line: usize, message: impl Into<String>) -> Self {
        Refused {
            kind: ErrorKind::Unsupported,
            line,
            message: message.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Flowchart,
    Sequence,
    Class,
    State,
    Er,
}

pub struct Source<'a> {
    pub kind: Kind,
    /// The header line and its number.
    pub header: (usize, &'a str),
    /// The lines after the header that hold anything, with their numbers from 1 in
    /// the source as given.
    pub lines: Vec<(usize, &'a str)>,
}

/// The first words of the types upstream 13.0.0 has and this stub does not draw.
const OTHER_TYPES: &[&str] = &[
    "gantt",
    "pie",
    "mindmap",
    "gitGraph",
    "journey",
    "timeline",
    "quadrantChart",
    "requirementDiagram",
    "C4Context",
    "C4Container",
    "C4Component",
    "C4Dynamic",
    "C4Deployment",
    "sankey",
    "sankey-beta",
    "xychart",
    "xychart-beta",
    "block",
    "block-beta",
    "packet",
    "packet-beta",
    "kanban",
    "architecture",
    "architecture-beta",
    "flowchart-elk",
    "zenuml",
    "info",
    "radar",
    "radar-beta",
    "treemap",
    "treemap-beta",
    "treeView-beta",
    "usecase",
    "venn",
    "venn-beta",
    "wardley",
    "wardley-beta",
    "railroad",
    "railroad-beta",
    "ishikawa",
    "ishikawa-beta",
    "cynefin",
    "cynefin-beta",
    "eventmodeling",
    "agentflow",
    "json",
    "swimlane",
];

pub fn read(source: &str, fault: Faulty) -> Result<Source<'_>, Refused> {
    let mut lines: Vec<(usize, &str)> = Vec::new();
    let mut in_front = false;
    let mut in_directive = false;
    let mut seen = false;
    let mut last = 1;
    for (i, raw) in source.lines().enumerate() {
        // The fault numbers the lines that remain instead of the lines as given.
        let n = if fault.on("line-after-stripping") {
            lines.len() + 1
        } else {
            i + 1
        };
        last = i + 1;
        let t = raw.trim();
        if in_front {
            in_front = t != "---";
            continue;
        }
        if in_directive {
            in_directive = !t.contains("}%%");
            continue;
        }
        if t.is_empty() {
            continue;
        }
        if !seen && t == "---" {
            in_front = true;
            seen = true;
            continue;
        }
        if t.starts_with("%%{") {
            if fault.on("panic-on-open-directive") && !t.contains("}%%") {
                panic!("a directive that is not closed on its line");
            }
            in_directive = !t.contains("}%%");
            continue;
        }
        if t.starts_with("%%") {
            continue;
        }
        seen = true;
        lines.push((n, raw));
    }
    if in_front {
        return Err(Refused::parse(last, "the front matter is not closed"));
    }
    let Some(&header) = lines.first() else {
        return Err(Refused::parse(1, "no diagram"));
    };
    let word = header
        .1
        .split(|c: char| c.is_whitespace() || c == ';')
        .find(|w| !w.is_empty())
        .unwrap_or("");
    let kind = match word {
        "graph" | "flowchart" => Kind::Flowchart,
        "sequenceDiagram" => Kind::Sequence,
        "classDiagram" => Kind::Class,
        "stateDiagram" => Kind::State,
        "erDiagram" => Kind::Er,
        "classDiagram-v2" if !fault.on("cl-v2-refused") => Kind::Class,
        "stateDiagram-v2" if !fault.on("st-v2-refused") => Kind::State,
        w if OTHER_TYPES.contains(&w) => {
            if fault.on("other-type-is-parse") {
                return Err(Refused::parse(
                    header.0,
                    format!("unknown diagram type {w}"),
                ));
            }
            return Err(Refused::unsupported(
                header.0,
                format!("{w} diagrams are not supported yet"),
            ));
        }
        w => {
            return Err(Refused::parse(
                header.0,
                format!("unknown diagram type {w}"),
            ))
        }
    };
    lines.remove(0);
    Ok(Source {
        kind,
        header,
        lines,
    })
}

/// A text as the contract wants it: `<br>` forms as a line feed, entity codes decoded.
pub fn text(raw: &str, fault: Faulty) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while !rest.is_empty() {
        if rest.starts_with('<') && !fault.on("break-kept") {
            if let Some(n) = break_len(rest) {
                out.push('\n');
                rest = &rest[n..];
                continue;
            }
        }
        if rest.starts_with('#') && !fault.on("entity-kept") {
            if let Some((c, n)) = entity(rest) {
                out.push(c);
                rest = &rest[n..];
                continue;
            }
        }
        let c = rest.chars().next().unwrap_or(' ');
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// The length of `<br>`, `<br/>` or `<br />` at the start of `s`.
fn break_len(s: &str) -> Option<usize> {
    let lower: String = s.chars().take(8).collect::<String>().to_ascii_lowercase();
    let after = lower.strip_prefix("<br")?;
    let inner = after.trim_start_matches(' ');
    let spaces = after.len() - inner.len();
    if inner.starts_with('>') {
        Some(3 + spaces + 1)
    } else if inner.starts_with("/>") {
        Some(3 + spaces + 2)
    } else {
        None
    }
}

/// `#35;` or `#quot;` at the start of `s`: the character and the length.
fn entity(s: &str) -> Option<(char, usize)> {
    let end = s[1..].find(';')? + 1;
    let name = &s[1..end];
    if name.is_empty() || name.len() > 8 {
        return None;
    }
    let c = if name.bytes().all(|b| b.is_ascii_digit()) {
        char::from_u32(name.parse().ok()?)?
    } else {
        match name {
            "quot" => '"',
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "apos" => '\'',
            "nbsp" => '\u{a0}',
            _ => return None,
        }
    };
    Some((c, end + 1))
}
