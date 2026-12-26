//! What every diagram type shares: front matter, directives and comments are taken
//! out, and the first remaining line names the diagram type.

use crate::structure::{Error, ErrorKind};

/// A diagram type that is built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Flowchart,
    Sequence,
    Class,
    State,
    Er,
}

/// A source without front matter, directives and comments.
#[derive(Clone, Debug, PartialEq)]
pub struct Source<'a> {
    pub kind: Kind,
    /// The line that names the type, with its line number (from 1, in the source as
    /// given). A flowchart reads its direction from it.
    pub header: (usize, &'a str),
    /// The lines after the header that hold anything, each with its line number.
    /// Blank lines and whole-line `%%` comments are left out; a comment after a
    /// statement is not removed here.
    pub lines: Vec<(usize, &'a str)>,
}

/// Types upstream has that are not built yet: an `unsupported` error names them.
const LATER: &[&str] = &[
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
    "sankey-beta",
    "xychart-beta",
    "block-beta",
    "packet-beta",
    "kanban",
    "architecture-beta",
    "flowchart-elk",
    "zenuml",
    "info",
    "radar-beta",
    "treemap-beta",
    "treeView-beta",
    "usecase",
    "venn-beta",
    "wardley-beta",
    "railroad-beta",
    "ishikawa-beta",
    "cynefin-beta",
    "eventmodeling",
    "agentflow",
    "json",
    "swimlane",
];

impl<'a> Source<'a> {
    pub fn read(source: &'a str) -> Result<Self, Error> {
        let mut lines: Vec<(usize, &'a str)> = Vec::new();
        let mut in_front = false;
        let mut in_directive = false;
        let mut seen_content = false;
        for (i, raw) in source.lines().enumerate() {
            let n = i + 1;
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
            if !seen_content && t == "---" {
                in_front = true;
                seen_content = true;
                continue;
            }
            if t.starts_with("%%{") {
                in_directive = !t.contains("}%%");
                continue;
            }
            if t.starts_with("%%") {
                continue;
            }
            seen_content = true;
            lines.push((n, raw));
        }
        if in_front {
            return Err(Error::parse(1, "the front matter is not closed"));
        }
        let Some(&header) = lines.first() else {
            return Err(Error::parse(1, "no diagram: the source is empty"));
        };
        let word = header
            .1
            .trim()
            .split(|c: char| c.is_whitespace() || c == ';')
            .next()
            .unwrap_or("");
        let kind = match word {
            "graph" | "flowchart" => Kind::Flowchart,
            "sequenceDiagram" => Kind::Sequence,
            "classDiagram" | "classDiagram-v2" => Kind::Class,
            "stateDiagram" | "stateDiagram-v2" => Kind::State,
            "erDiagram" => Kind::Er,
            w if LATER.contains(&w) => {
                return Err(Error {
                    kind: ErrorKind::Unsupported,
                    line: header.0,
                    message: format!("{w} diagrams are not supported yet"),
                });
            }
            w => {
                return Err(Error::parse(
                    header.0,
                    format!("unknown diagram type {w:?}"),
                ));
            }
        };
        lines.remove(0);
        Ok(Source {
            kind,
            header,
            lines,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn front_matter_directives_and_comments_are_left_out() {
        let s = Source::read(
            "---\ntitle: T\n---\n%%{init: {\n 'theme': 'dark'}}%%\n%% note\n\nflowchart LR\n  a --> b\n",
        )
        .unwrap();
        assert_eq!(s.kind, Kind::Flowchart);
        assert_eq!(s.header, (8, "flowchart LR"));
        assert_eq!(s.lines, vec![(9, "  a --> b")]);
    }

    #[test]
    fn types_not_built_are_unsupported_and_unknown_ones_are_errors() {
        let e = Source::read("\ngantt\n title T\n").unwrap_err();
        assert_eq!((e.kind, e.line), (ErrorKind::Unsupported, 2));
        let e = Source::read("hello\n").unwrap_err();
        assert_eq!((e.kind, e.line), (ErrorKind::Parse, 1));
        assert_eq!(Source::read("").unwrap_err().kind, ErrorKind::Parse);
        for (source, kind) in [
            ("classDiagram\n", Kind::Class),
            ("classDiagram-v2\n", Kind::Class),
            ("stateDiagram\n", Kind::State),
            ("stateDiagram-v2\n", Kind::State),
            ("erDiagram\n", Kind::Er),
        ] {
            assert_eq!(Source::read(source).unwrap().kind, kind);
        }
    }
}
