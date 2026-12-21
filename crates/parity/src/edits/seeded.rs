//! Faulty editors with a known answer: each makes one mistake an editor could
//! make, built from a case's source and expected file, and the harness must
//! flag it on every case it applies to (docs/specs/12-evals.md, "Detection"
//! under the edited-document round trip).

use std::fs;
use std::path::Path;

use crate::roundtrip::xml::{decimal, Element, Node, Tree};
use crate::roundtrip::Tally;

use super::expect::{
    attribute, cells_of, cells_of_mut, child_mut, file, file_mut, is, is_cell, is_page, is_wrapper,
    name,
};
use super::judge::{is_passthrough_attribute, visit, Material};
use super::write::to_xml;
use super::{Case, FnEditor, Options, Run};

/// What a faulty editor has to work with.
pub struct Input<'a> {
    pub material: &'a Material,
    /// The JSON strings of the operation script.
    pub named: &'a [String],
}

pub struct Fault {
    pub name: &'static str,
    pub what: &'static str,
    /// The checks that must fail on every case the fault applies to.
    pub flagged_by: &'static [&'static str],
    /// The file the faulty editor writes, or `None` when the fault cannot be
    /// made on this case.
    pub apply: fn(&Input<'_>) -> Option<Vec<u8>>,
}

fn bytes(tree: &Tree) -> Vec<u8> {
    to_xml(tree).into_bytes()
}

fn ignores_the_edit(input: &Input<'_>) -> Option<Vec<u8>> {
    (!input.material.footprint.is_empty()).then(|| bytes(&input.material.source))
}

/// Removes the first attribute the format does not define, on an element the
/// edit does not touch.
fn drops_passthrough_elsewhere(input: &Input<'_>) -> Option<Vec<u8>> {
    let footprint = &input.material.footprint;
    if footprint.is_empty() {
        return None;
    }
    let mut tree = input.material.expected.clone();
    let mut done = false;
    visit(&mut tree.nodes, "", &mut |path, e| {
        if done || footprint.touches(path) || footprint.within_changed_element(path) {
            return;
        }
        let found = e
            .attributes
            .keys()
            .find(|n| n.namespace.is_some() || is_passthrough_attribute(e, &n.local))
            .cloned();
        // Attributes of other namespaces are passthrough on format elements only.
        let found = found.filter(|n| n.namespace.is_none() || is_passthrough_attribute(e, "\u{0}"));
        if let Some(n) = found {
            e.attributes.remove(&n);
            done = true;
        }
    });
    done.then(|| bytes(&tree))
}

fn geometry_of(cell: &mut Element) -> Option<&mut Element> {
    let inner = if is_wrapper(cell) {
        child_mut(cell, "mxCell")?
    } else {
        cell
    };
    if attribute(inner, "vertex") != Some("1") {
        return None;
    }
    let geometry = child_mut(inner, "mxGeometry")?;
    (attribute(geometry, "relative") != Some("1")).then_some(geometry)
}

/// Leaves the edit undone and moves a vertex the edit does not touch (and that
/// is not inside something the edit removes, such as a page).
fn moves_the_wrong_cell(input: &Input<'_>) -> Option<Vec<u8>> {
    let footprint = &input.material.footprint;
    if footprint.is_empty() {
        return None;
    }
    let mut tree = input.material.source.clone();
    let mut done = false;
    visit(&mut tree.nodes, "", &mut |path, e| {
        if done
            || !(is(e, "mxCell") || is_wrapper(e))
            || footprint.touches(path)
            || footprint.within_changed_element(path)
        {
            return;
        }
        // An mxCell inside a wrapper is reached through the wrapper.
        if is(e, "mxCell") && attribute(e, "id").is_none() {
            return;
        }
        if let Some(geometry) = geometry_of(e) {
            let x = attribute(geometry, "x").map_or(Some(0.0), decimal);
            if let Some(x) = x {
                geometry
                    .attributes
                    .insert(name("x"), format!("{}", x + 10.0));
                done = true;
            }
        }
    });
    done.then(|| bytes(&tree))
}

fn cells(page: &Element) -> Vec<(&str, &Element)> {
    cells_of(page).map_or_else(Vec::new, |root| {
        root.children
            .iter()
            .filter(|n| is_cell(n))
            .filter_map(|n| match n {
                Node::Element(e) => Some((attribute(e, "id")?, e)),
                _ => None,
            })
            .collect()
    })
}

/// Makes the edit on the cells the script names and leaves every other cell
/// the edit changes or removes as the source has it: the connected edge that
/// was not updated, the child that did not move with its parent.
fn forgets_dependents(input: &Input<'_>) -> Option<Vec<u8>> {
    let source = file(&input.material.source).ok()?;
    let mut tree = input.material.expected.clone();
    let mut done = false;
    for page in source.children.iter().filter(|n| is_page(n)) {
        let Node::Element(page) = page else { continue };
        let id = attribute(page, "id")?;
        let Some(target) = file_mut(&mut tree)
            .ok()?
            .children
            .iter_mut()
            .find_map(|n| match n {
                Node::Element(p) if is(p, "diagram") && attribute(p, "id") == Some(id) => Some(p),
                _ => None,
            })
            .and_then(cells_of_mut)
        else {
            continue;
        };
        let mut previous: Option<&str> = None;
        for (cell, element) in cells(page) {
            let named = input.named.iter().any(|n| n == cell);
            let at = target.children.iter().position(
                |n| matches!(n, Node::Element(e) if is_cell(n) && attribute(e, "id") == Some(cell)),
            );
            match at {
                Some(i) => {
                    if !named && target.children[i] != Node::Element(element.clone()) {
                        target.children[i] = Node::Element(element.clone());
                        done = true;
                    }
                    previous = Some(cell);
                }
                None if !named => {
                    let after = previous.and_then(|p| {
                        target.children.iter().position(
                            |n| matches!(n, Node::Element(e) if attribute(e, "id") == Some(p)),
                        )
                    });
                    let i = after.map_or(0, |i| i + 1);
                    target.children.insert(i, Node::Element(element.clone()));
                    previous = Some(cell);
                    done = true;
                }
                None => {}
            }
        }
    }
    done.then(|| bytes(&tree))
}

fn escape_again(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Escapes every label the edit writes a second time.
fn double_escapes_labels(input: &Input<'_>) -> Option<Vec<u8>> {
    let footprint = &input.material.footprint;
    let mut tree = input.material.expected.clone();
    let mut done = false;
    visit(&mut tree.nodes, "", &mut |path, e| {
        let label = if is(e, "mxCell") {
            "value"
        } else if is_wrapper(e) {
            "label"
        } else {
            return;
        };
        if !footprint.has_attribute(&format!("{path}/@{label}")) {
            return;
        }
        if let Some(value) = e.attributes.get_mut(&name(label)) {
            let escaped = escape_again(value);
            if escaped != *value {
                *value = escaped;
                done = true;
            }
        }
    });
    done.then(|| bytes(&tree))
}

/// The faulty editors for scripts that must be applied.
pub const FAULTS: &[Fault] = &[
    Fault {
        name: "ignores-the-edit",
        what: "writes the source back unchanged",
        flagged_by: &["edit"],
        apply: ignores_the_edit,
    },
    Fault {
        name: "drops-passthrough-elsewhere",
        what: "makes the edit and drops an unknown attribute from an element the edit does not touch",
        flagged_by: &["outside"],
        apply: drops_passthrough_elsewhere,
    },
    Fault {
        name: "moves-the-wrong-cell",
        what: "leaves the edit undone and moves another vertex by 10",
        flagged_by: &["edit", "outside"],
        apply: moves_the_wrong_cell,
    },
    Fault {
        name: "forgets-dependents",
        what: "changes only the cells the script names: connected edges, children and parents stay as they were",
        flagged_by: &["edit"],
        apply: forgets_dependents,
    },
    Fault {
        name: "double-escapes-labels",
        what: "makes the edit and escapes the labels it writes twice",
        flagged_by: &["edit"],
        apply: double_escapes_labels,
    },
];

/// The name of the fault for scripts that must be refused: the editor writes
/// the source back instead of refusing.
pub const WRITES_ON_REJECTION: &str = "writes-on-rejection";

/// The strings of a JSON text, unescaped. Enough to know which ids a script
/// names; not a JSON parser.
pub fn json_strings(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut s = String::new();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => match chars.next() {
                    Some('n') => s.push('\n'),
                    Some('t') => s.push('\t'),
                    Some('r') => s.push('\r'),
                    Some('b') => s.push('\u{8}'),
                    Some('f') => s.push('\u{c}'),
                    Some('u') => {
                        let hex: String = chars.by_ref().take(4).collect();
                        let unit = u32::from_str_radix(&hex, 16).unwrap_or(0xfffd);
                        s.push(char::from_u32(unit).unwrap_or('\u{fffd}'));
                    }
                    Some(other) => s.push(other),
                    None => {}
                },
                c => s.push(c),
            }
        }
        out.push(s);
    }
    out
}

fn material(case: &Case) -> Result<(Material, Vec<String>), String> {
    let expected = case
        .expected
        .as_ref()
        .ok_or("the case expects a rejection")?;
    let read = |p: &Path| fs::read(p).map_err(|e| format!("cannot read {}: {e}", p.display()));
    let material = Material::new(&read(&case.source)?, &read(expected)?)?;
    let ops = String::from_utf8_lossy(&read(&case.ops)?).into_owned();
    Ok((material, json_strings(&ops)))
}

/// How the harness responds to one faulty editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detection {
    pub name: &'static str,
    pub what: &'static str,
    /// Cases the fault can be made on.
    pub applies: usize,
    pub edit: Tally,
    pub outside: Tally,
    pub rejected: Tally,
    /// Cases on which a check that must flag the fault did not.
    pub missed: Vec<String>,
}

fn detection(name: &'static str, what: &'static str, flagged_by: &[&str], run: &Run) -> Detection {
    Detection {
        name,
        what,
        applies: run.cases.len(),
        edit: run.tally("edit"),
        outside: run.tally("outside"),
        rejected: run.tally("rejected"),
        missed: run
            .cases
            .iter()
            .filter(|c| {
                flagged_by.iter().any(|check| {
                    !c.checks()
                        .into_iter()
                        .any(|(n, result)| n == *check && result.failed())
                })
            })
            .map(|c| c.name.clone())
            .collect(),
    }
}

/// Runs every faulty editor over the cases it applies to.
pub fn detect(cases: &[Case], out: &Path) -> std::io::Result<Vec<Detection>> {
    let mut rows = Vec::new();
    for fault in FAULTS {
        let made = |case: &Case| -> Option<Vec<u8>> {
            let (material, named) = material(case).ok()?;
            (fault.apply)(&Input {
                material: &material,
                named: &named,
            })
        };
        let applicable: Vec<Case> = cases
            .iter()
            .filter(|c| made(c).is_some())
            .cloned()
            .collect();
        let editor = FnEditor {
            name: fault.name.to_owned(),
            function: |case: &Case| Ok(made(case)),
        };
        let options = Options {
            editor: &editor,
            reference: None,
        };
        let run = super::run(&applicable, &out.join(fault.name), &options)?;
        rows.push(detection(fault.name, fault.what, fault.flagged_by, &run));
    }
    let rejects: Vec<Case> = cases.iter().filter(|c| c.rejected()).cloned().collect();
    let editor = FnEditor {
        name: WRITES_ON_REJECTION.to_owned(),
        function: |case: &Case| fs::read(&case.source).map(Some).map_err(|e| e.to_string()),
    };
    let options = Options {
        editor: &editor,
        reference: None,
    };
    let run = super::run(&rejects, &out.join(WRITES_ON_REJECTION), &options)?;
    rows.push(detection(
        WRITES_ON_REJECTION,
        "applies nothing and writes the source back where the script must be refused",
        &["rejected"],
        &run,
    ));
    Ok(rows)
}

/// The control: an editor that writes the expected file, and nothing for a
/// script that must be refused. It must pass every case.
pub fn control(cases: &[Case], out: &Path) -> std::io::Result<Run> {
    let editor = FnEditor {
        name: "control: the expected file".to_owned(),
        function: |case: &Case| match &case.expected {
            Some(expected) => fs::read(expected).map(Some).map_err(|e| e.to_string()),
            None => Ok(None),
        },
    };
    let options = Options {
        editor: &editor,
        reference: None,
    };
    super::run(cases, out, &options)
}

/// The detection table as text.
pub fn detection_table(rows: &[Detection]) -> String {
    use std::fmt::Write as _;
    let width = rows.iter().map(|r| r.name.len()).max().unwrap_or(5).max(5);
    let flagged = |t: &Tally| {
        if t.measured() == 0 {
            "-".to_owned()
        } else {
            format!("{} / {}", t.fail, t.measured())
        }
    };
    let mut out = format!(
        "{:width$}  cases  edit flags  outside flags  rejected flags  missed\n",
        "fault"
    );
    for r in rows {
        let _ = writeln!(
            out,
            "{:width$}  {:5}  {:>10}  {:>13}  {:>14}  {:>6}",
            r.name,
            r.applies,
            flagged(&r.edit),
            flagged(&r.outside),
            flagged(&r.rejected),
            r.missed.len()
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_strings_are_unescaped() {
        assert_eq!(
            json_strings(r#"[{"Move": {"id": "a\"b\\cé", "to": {"x": 1}}}]"#),
            ["Move", "id", "a\"b\\c\u{e9}", "to", "x"]
        );
    }

    const SOURCE: &str = r#"<mxfile><diagram id="p" name="P"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/><mxCell id="a" value="A" vertex="1" parent="1" keep="k"><mxGeometry x="10" y="20" width="80" height="40" as="geometry"/></mxCell><mxCell id="b" value="B" vertex="1" parent="1" keep="k"><mxGeometry x="200" y="20" width="80" height="40" as="geometry"/></mxCell><mxCell id="e" edge="1" parent="1" source="a" target="b"><mxGeometry relative="1" as="geometry"/></mxCell></root></mxGraphModel></diagram></mxfile>"#;

    fn input(expected: &str, ops: &str) -> (Material, Vec<String>) {
        (
            Material::new(SOURCE.as_bytes(), expected.as_bytes()).unwrap(),
            json_strings(ops),
        )
    }

    fn made(fault: &str, expected: &str, ops: &str) -> Option<String> {
        let (material, named) = input(expected, ops);
        let fault = FAULTS.iter().find(|f| f.name == fault).unwrap();
        (fault.apply)(&Input {
            material: &material,
            named: &named,
        })
        .map(|b| String::from_utf8(b).unwrap())
    }

    #[test]
    fn each_fault_makes_its_mistake() {
        let relabelled = SOURCE.replace(r#"value="A""#, r#"value="A &amp; &lt;b&gt;""#);
        let ops = r#"[{"SetLabel": {"page": "p", "id": "a", "text": "A & <b>"}}]"#;
        let out = made("double-escapes-labels", &relabelled, ops).unwrap();
        assert!(out.contains("A &amp;amp; &amp;lt;b&amp;gt;"), "{out}");
        let out = made("drops-passthrough-elsewhere", &relabelled, ops).unwrap();
        assert_eq!(out.matches("keep=").count(), 1);
        assert!(
            out.contains(r#"id="a" value="A &amp; &lt;b&gt;" parent="1" vertex="1" keep="k""#),
            "{out}"
        );
        let out = made("moves-the-wrong-cell", &relabelled, ops).unwrap();
        assert!(
            out.contains(r#"x="210""#) && out.contains(r#"value="A""#),
            "{out}"
        );
        assert!(made("forgets-dependents", &relabelled, ops).is_none());

        // Deleting `a` with its edge: the editor that forgets the edge keeps it.
        let deleted = SOURCE
            .split_once(r#"<mxCell id="a""#)
            .map(|(head, rest)| {
                let (_, rest) = rest.split_once(r#"<mxCell id="b""#).unwrap();
                let (b, tail) = rest.split_once(r#"<mxCell id="e""#).unwrap();
                let (_, tail) = tail.split_once("</mxCell>").unwrap();
                format!("{head}<mxCell id=\"b\"{b}{tail}")
            })
            .unwrap();
        let ops = r#"[{"DeleteElements": {"page": "p", "ids": ["a"], "include_edges": true}}]"#;
        let out = made("forgets-dependents", &deleted, ops).unwrap();
        assert!(
            out.contains(r#"id="e""#) && !out.contains(r#"id="a""#),
            "{out}"
        );
        assert!(made("double-escapes-labels", &deleted, ops).is_none());
    }
}
