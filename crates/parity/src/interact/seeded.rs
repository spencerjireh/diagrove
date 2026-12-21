//! Faulty editors with a known answer, for the interaction judge: each makes
//! one mistake an editor could make, built from a case's source and expected
//! file, and the harness must flag it on every case it applies to
//! (docs/specs/12-evals.md, "Pointer interactions against draw.io").

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use crate::edits::expect::{attribute, is, name};
use crate::edits::judge::{visit, Material};
use crate::edits::seeded as edit_faults;
use crate::edits::write::to_xml;
use crate::roundtrip::xml::{decimal, Tree};
use crate::roundtrip::Tally;

use super::{Case, FnEditor, Options, Run};

pub struct Fault {
    pub name: &'static str,
    pub what: &'static str,
    /// The checks that must fail on every case the fault applies to.
    pub flagged_by: &'static [&'static str],
    /// The file the faulty editor writes, or `None` when the fault cannot be
    /// made on this case.
    pub apply: fn(&Material) -> Option<Vec<u8>>,
}

fn bytes(tree: &Tree) -> Vec<u8> {
    to_xml(tree).into_bytes()
}

fn ignores_the_gesture(material: &Material) -> Option<Vec<u8>> {
    (!material.footprint.is_empty()).then(|| bytes(&material.source))
}

/// One of the edit judge's faults, which need nothing from the script here.
fn edit_fault(fault: &str, material: &Material) -> Option<Vec<u8>> {
    let fault = edit_faults::FAULTS.iter().find(|f| f.name == fault)?;
    (fault.apply)(&edit_faults::Input {
        material,
        named: &[],
    })
}

fn drops_passthrough_elsewhere(material: &Material) -> Option<Vec<u8>> {
    edit_fault("drops-passthrough-elsewhere", material)
}

fn moves_the_wrong_cell(material: &Material) -> Option<Vec<u8>> {
    edit_fault("moves-the-wrong-cell", material)
}

fn is_coordinate(element: &str, attribute: &str) -> bool {
    matches!(element, "mxGeometry" | "mxRectangle" | "mxPoint")
        && matches!(attribute, "x" | "y" | "width" | "height")
}

/// Every number the gesture writes, one unit further: a coordinate (a geometry
/// value, a waypoint, a free end) or a number in a style value the gesture
/// changes (a rotation, a connection point). What an editor writes when its
/// snapping, hit testing or handle position is off by a pixel.
fn off_by_one(material: &Material) -> Option<Vec<u8>> {
    let footprint = &material.footprint;
    let mut tree = material.expected.clone();
    let source_styles = styles(&material.source);
    let mut done = false;
    visit(&mut tree.nodes, "", &mut |path, e| {
        let element = e.name.local.clone();
        if e.name.namespace.is_some() {
            return;
        }
        let names: Vec<_> = e.attributes.keys().cloned().collect();
        for n in names {
            let at = format!("{path}/@{}", n.local);
            if n.namespace.is_some() || !footprint.has_attribute(&at) {
                continue;
            }
            let Some(value) = e.attributes.get_mut(&n) else {
                continue;
            };
            if is_coordinate(&element, &n.local) {
                if let Some(x) = decimal(value) {
                    *value = format!("{}", x + 1.0);
                    done = true;
                }
            } else if element == "mxCell" && n.local == "style" {
                let before = attribute_of(&source_styles, path);
                let changed: Vec<String> = value
                    .split(';')
                    .map(|item| match item.split_once('=') {
                        Some((k, v))
                            if decimal(v).is_some() && before.get(k).copied() != Some(v) =>
                        {
                            done = true;
                            format!("{k}={}", decimal(v).unwrap_or(0.0) + 1.0)
                        }
                        _ => item.to_owned(),
                    })
                    .collect();
                *value = changed.join(";");
            }
        }
    });
    done.then(|| bytes(&tree))
}

/// The style of every cell of a tree, by the path of its `mxCell`.
fn styles(tree: &Tree) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut tree = tree.clone();
    visit(&mut tree.nodes, "", &mut |path, e| {
        if is(e, "mxCell") {
            if let Some(style) = attribute(e, "style") {
                out.push((path.to_owned(), style.to_owned()));
            }
        }
    });
    out
}

/// The style items of the cell at `path`, empty if the source has none.
fn attribute_of<'a>(
    styles: &'a [(String, String)],
    path: &str,
) -> std::collections::BTreeMap<&'a str, &'a str> {
    styles
        .iter()
        .find(|(p, _)| p == path)
        .map(|(_, s)| s.split(';').filter_map(|i| i.split_once('=')).collect())
        .unwrap_or_default()
}

/// Cells the gesture creates get a style of the editor's own instead of
/// draw.io's (`html=1;` alone): what an editor writes when it does not take
/// draw.io's default edge style or the style of the cell it copies.
fn own_style_for_new_cells(material: &Material) -> Option<Vec<u8>> {
    let mut ids = BTreeSet::new();
    let mut source = material.source.clone();
    visit(&mut source.nodes, "", &mut |_, e| {
        if is(e, "mxCell") {
            if let Some(id) = attribute(e, "id") {
                ids.insert(id.to_owned());
            }
        }
    });
    let mut tree = material.expected.clone();
    let mut done = false;
    visit(&mut tree.nodes, "", &mut |_, e| {
        let new = is(e, "mxCell")
            && attribute(e, "id").is_some_and(|id| !ids.contains(id))
            && (attribute(e, "vertex") == Some("1") || attribute(e, "edge") == Some("1"));
        if new && attribute(e, "style") != Some("html=1;") {
            e.attributes.insert(name("style"), "html=1;".to_owned());
            done = true;
        }
    });
    done.then(|| bytes(&tree))
}

pub const FAULTS: &[Fault] = &[
    Fault {
        name: "ignores-the-gesture",
        what: "writes the source back unchanged, as a copy does",
        flagged_by: &["edit"],
        apply: ignores_the_gesture,
    },
    Fault {
        name: "drops-passthrough-elsewhere",
        what: "makes the gesture's change and drops an unknown attribute from an element it does not touch",
        flagged_by: &["outside"],
        apply: drops_passthrough_elsewhere,
    },
    Fault {
        name: "moves-the-wrong-cell",
        what: "leaves the gesture undone and moves another shape by 10",
        flagged_by: &["edit", "outside"],
        apply: moves_the_wrong_cell,
    },
    Fault {
        name: "off-by-one",
        what: "makes the gesture's change with every number it writes one unit off",
        flagged_by: &["edit"],
        apply: off_by_one,
    },
    Fault {
        name: "own-style-for-new-cells",
        what: "gives the cells the gesture creates a style of its own instead of draw.io's",
        flagged_by: &["edit"],
        apply: own_style_for_new_cells,
    },
];

fn material(case: &Case) -> Option<Material> {
    let source = fs::read(&case.source).ok()?;
    let expected = fs::read(&case.expected).ok()?;
    Material::new(&source, &expected).ok()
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
    /// Cases on which a check that must flag the fault did not.
    pub missed: Vec<String>,
}

/// Runs every faulty editor over the cases it applies to.
pub fn detect(cases: &[Case], out: &Path) -> std::io::Result<Vec<Detection>> {
    let mut rows = Vec::new();
    for fault in FAULTS {
        let made = |case: &Case| -> Option<Vec<u8>> { (fault.apply)(&material(case)?) };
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
        rows.push(Detection {
            name: fault.name,
            what: fault.what,
            applies: run.cases.len(),
            edit: run.tally("edit"),
            outside: run.tally("outside"),
            missed: run
                .cases
                .iter()
                .filter(|c| {
                    fault.flagged_by.iter().any(|check| {
                        !c.checks()
                            .into_iter()
                            .any(|(n, result)| n == *check && result.failed())
                    })
                })
                .map(|c| c.name.clone())
                .collect(),
        });
    }
    Ok(rows)
}

/// The control: an editor that writes the expected file. It must pass every
/// case.
pub fn control(cases: &[Case], out: &Path) -> std::io::Result<Run> {
    let editor = FnEditor {
        name: "control: the expected file".to_owned(),
        function: |case: &Case| {
            fs::read(&case.expected)
                .map(Some)
                .map_err(|e| e.to_string())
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
        "{:width$}  cases  edit flags  outside flags  missed\n",
        "fault"
    );
    for r in rows {
        let _ = writeln!(
            out,
            "{:width$}  {:5}  {:>10}  {:>13}  {:>6}",
            r.name,
            r.applies,
            flagged(&r.edit),
            flagged(&r.outside),
            r.missed.len()
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = r#"<mxfile><diagram id="p" name="P"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/><mxCell id="a" value="A" style="html=1;" vertex="1" parent="1" keep="k"><mxGeometry x="10" y="20" width="80" height="40" as="geometry"/></mxCell><mxCell id="b" value="B" style="html=1;" vertex="1" parent="1" keep="k"><mxGeometry x="200" y="20" width="80" height="40" as="geometry"/></mxCell></root></mxGraphModel></diagram></mxfile>"#;

    fn made(fault: &str, expected: &str) -> Option<String> {
        let material = Material::new(SOURCE.as_bytes(), expected.as_bytes()).unwrap();
        let fault = FAULTS.iter().find(|f| f.name == fault).unwrap();
        (fault.apply)(&material).map(|b| String::from_utf8(b).unwrap())
    }

    #[test]
    fn each_fault_makes_its_mistake() {
        let moved = SOURCE.replace(r#"x="10""#, r#"x="40""#);
        let out = made("off-by-one", &moved).unwrap();
        assert!(
            out.contains(r#"x="41""#) && out.contains(r#"y="20""#),
            "{out}"
        );
        let rotated = SOURCE.replacen(r#"style="html=1;""#, r#"style="html=1;rotation=30;""#, 1);
        let out = made("off-by-one", &rotated).unwrap();
        assert!(out.contains("rotation=31"), "{out}");
        assert!(made("own-style-for-new-cells", &moved).is_none());
        let added = SOURCE.replace(
            "</root>",
            r#"<mxCell id="n" style="edgeStyle=orthogonalEdgeStyle;html=1;" edge="1" parent="1" source="a" target="b"><mxGeometry relative="1" as="geometry"/></mxCell></root>"#,
        );
        let out = made("own-style-for-new-cells", &added).unwrap();
        assert!(out.contains(r#"id="n" style="html=1;""#), "{out}");
        assert_eq!(
            made("ignores-the-gesture", &moved)
                .unwrap()
                .matches(r#"x="10""#)
                .count(),
            1
        );
        assert!(made("ignores-the-gesture", SOURCE).is_none());
        let out = made("drops-passthrough-elsewhere", &moved).unwrap();
        assert_eq!(out.matches("keep=").count(), 1);
    }
}
