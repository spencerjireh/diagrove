//! Reading the scene `diagrove to-excalidraw` writes (with `serde_json`, nothing of
//! the product) and holding it to the expected elements.

use crate::num;
use crate::xmodel::{Element, Exported, Note, Want};
use crate::xpic;
use serde_json::{Map, Value};
use std::collections::HashSet;

/// Numbers are written without an exponent and with at most six decimals (an angle
/// has six, everything else two; the members are held to their own count later).
fn number_forms(text: &str) -> Result<(), String> {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                i += 1;
            }
            b'-' | b'0'..=b'9' => {
                let start = i;
                while i < b.len() && matches!(b[i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
                {
                    i += 1;
                }
                let token = &text[start..i];
                if token.contains(['e', 'E']) {
                    return Err(format!("the number {token} is written with an exponent"));
                }
                if token == "-0" || token.trim_end_matches('0') == "-0." {
                    return Err("a number is written -0".to_owned());
                }
                if let Some((_, frac)) = token.split_once('.') {
                    if frac.trim_end_matches('0').len() > 6 {
                        return Err(format!("the number {token} has more than six decimals"));
                    }
                }
            }
            _ => i += 1,
        }
    }
    Ok(())
}

/// The written scene: one JSON object in UTF-8.
pub fn read(bytes: &[u8]) -> Result<Value, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "the scene is not UTF-8".to_owned())?;
    let v: Value = serde_json::from_str(text).map_err(|e| format!("the scene is not JSON: {e}"))?;
    if !v.is_object() {
        return Err("the scene is not a JSON object".to_owned());
    }
    if !v.get("elements").is_some_and(Value::is_array) {
        return Err("the scene has no array `elements`".to_owned());
    }
    number_forms(text)?;
    Ok(v)
}

/// The elements of a scene that are objects.
pub fn elements(scene: &Value) -> Vec<&Map<String, Value>> {
    scene
        .get("elements")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_object).collect())
        .unwrap_or_default()
}

/// Equal as JSON, numbers by value.
pub fn same_json(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same_json(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, p)| y.get(k).is_some_and(|q| same_json(p, q)))
        }
        _ => a == b,
    }
}

fn two_decimals(g: f64) -> bool {
    num::round2(g).parse::<f64>().ok() == Some(g)
}

fn exact(v: f64, g: f64) -> bool {
    num::variants(&num::expect(v, false))
        .iter()
        .any(|t| t.parse::<f64>().ok() == Some(g))
}

fn loose(v: f64, g: f64) -> bool {
    (g - v).abs() <= 0.01 + 1e-9 && two_decimals(g)
}

fn show_number(v: f64) -> String {
    num::show(&num::expect(v, false))
}

pub fn show(w: &Want) -> String {
    match w {
        Want::Is(v) => v.to_string(),
        Want::N(v) => show_number(*v),
        Want::Loose(v) => format!("{} (within 0.01)", num::round2(*v)),
        Want::Angle(v) => num::round_to(*v, 6),
        Want::Points(p, l) => format!(
            "[{}]{}",
            p.iter()
                .map(|(x, y)| format!("[{},{}]", num::round2(*x), num::round2(*y)))
                .collect::<Vec<_>>()
                .join(","),
            if *l { " (within 0.01)" } else { "" }
        ),
        Want::Either(v) => v
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join(" or "),
        Want::Bag(v) => format!("{} (in any order)", Value::Array(v.clone())),
        Want::NullOrAbsent => "null or absent".to_owned(),
        Want::Free(_) => "a number of two decimals".to_owned(),
    }
}

/// Whether a member is what the contract gives.
pub fn member(want: &Want, got: Option<&Value>) -> bool {
    let Some(got) = got else {
        return matches!(want, Want::NullOrAbsent);
    };
    match want {
        Want::Is(v) => same_json(v, got),
        Want::N(v) => got.as_f64().is_some_and(|g| exact(*v, g)),
        Want::Loose(v) => got.as_f64().is_some_and(|g| loose(*v, g)),
        Want::Angle(v) => got.as_f64().is_some_and(|g| (g - v).abs() <= 5.000_001e-7),
        Want::Points(pts, l) => got.as_array().is_some_and(|a| {
            a.len() == pts.len()
                && a.iter().zip(pts).all(|(g, p)| {
                    g.as_array().is_some_and(|g| {
                        g.len() == 2
                            && [(p.0, &g[0]), (p.1, &g[1])].iter().all(|(v, g)| {
                                g.as_f64()
                                    .is_some_and(|g| if *l { loose(*v, g) } else { exact(*v, g) })
                            })
                    })
                })
        }),
        Want::Either(vs) => vs.iter().any(|v| same_json(v, got)),
        Want::Bag(vs) => got.as_array().is_some_and(|a| {
            let mut left: Vec<&Value> = a.iter().collect();
            a.len() == vs.len()
                && vs
                    .iter()
                    .all(|v| match left.iter().position(|g| same_json(v, g)) {
                        Some(i) => {
                            left.swap_remove(i);
                            true
                        }
                        None => false,
                    })
        }),
        Want::NullOrAbsent => got.is_null(),
        Want::Free(_) => got.as_f64().is_some_and(two_decimals),
    }
}

fn id_of(e: &Map<String, Value>) -> String {
    e.get("id")
        .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned))
        .unwrap_or_else(|| "(no id)".to_owned())
}

fn order(got: &[&Map<String, Value>]) -> String {
    got.iter().map(|e| id_of(e)).collect::<Vec<_>>().join(" ")
}

fn same_element(want: &Element, got: &Map<String, Value>) -> Result<(), String> {
    let mut problems = Vec::new();
    for (k, w) in &want.members {
        if !member(w, got.get(k)) {
            problems.push(format!(
                "`{k}` is {}, not {}",
                got.get(k)
                    .map_or_else(|| "missing".to_owned(), Value::to_string),
                show(w)
            ));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("; "))
    }
}

fn top(got: &Value, key: &str, want: &Value) -> Result<(), String> {
    match got.get(key) {
        Some(v) if same_json(v, want) => Ok(()),
        Some(v) => Err(format!("the scene's `{key}` is {v}, not {want}")),
        None => Err(format!("the scene has no `{key}`")),
    }
}

/// The first way the written scene differs from the expected one.
pub fn same_scene(want: &Exported, got: &Value) -> Result<(), String> {
    top(got, "type", &Value::from("excalidraw"))?;
    top(got, "version", &Value::from(2))?;
    top(got, "source", &Value::from("diagrove"))?;
    let state = got
        .get("appState")
        .and_then(Value::as_object)
        .ok_or("the scene has no object `appState`")?;
    if state.get("viewBackgroundColor").and_then(Value::as_str) != Some(want.background.as_str()) {
        return Err(format!(
            "`appState.viewBackgroundColor` is {}, not {:?}",
            state
                .get("viewBackgroundColor")
                .map_or_else(|| "missing".to_owned(), Value::to_string),
            want.background
        ));
    }
    if state.get("gridSize") != Some(&Value::Null) {
        return Err("`appState.gridSize` is not null".to_owned());
    }
    let raw = got
        .get("elements")
        .and_then(Value::as_array)
        .ok_or("the scene has no array `elements`")?;
    let got_elements = elements(got);
    if got_elements.len() != raw.len() {
        return Err("an entry of `elements` is not an object".to_owned());
    }
    for (i, (w, g)) in want.elements.iter().zip(&got_elements).enumerate() {
        let (wid, wtype) = (
            w.text("id").unwrap_or_default(),
            w.text("type").unwrap_or_default(),
        );
        let name = format!(
            "element {} ({wtype} {wid:?}, from cell {:?})",
            i + 1,
            w.cell
        );
        if g.get("id").and_then(Value::as_str) != Some(wid) {
            return Err(format!(
                "{name}: the element written there has the id {} (order written: {})",
                id_of(g),
                order(&got_elements)
            ));
        }
        same_element(w, g).map_err(|e| format!("{name}: {e}"))?;
        if let Some(d) = &w.drawn {
            // A drawn shape: its box, and its picture in `files`.
            let (width, height) = xpic::element_box(d, g).map_err(|e| format!("{name}: {e}"))?;
            let entry = got
                .get("files")
                .and_then(|f| f.get(wid))
                .ok_or_else(|| format!("{name}: `files` has no entry {wid:?}"))?;
            let picture = xpic::file_picture(wid, entry).map_err(|e| format!("{name}: {e}"))?;
            xpic::picture(&picture, width, height).map_err(|e| format!("{name}: {e}"))?;
        }
    }
    if want.elements.len() != got_elements.len() {
        return Err(format!(
            "{} elements, not {} (written: {})",
            got_elements.len(),
            want.elements.len(),
            order(&got_elements)
        ));
    }
    let files = got
        .get("files")
        .and_then(Value::as_object)
        .ok_or("the scene has no object `files`")?;
    for (id, w) in &want.files {
        let g = files
            .get(id)
            .and_then(Value::as_object)
            .ok_or_else(|| format!("`files` has no entry {id:?}"))?;
        for (k, v) in w.as_object().into_iter().flatten() {
            if !g.get(k).is_some_and(|x| same_json(x, v)) {
                return Err(format!(
                    "`files[{id:?}].{k}` is {}, not {v}",
                    g.get(k)
                        .map_or_else(|| "missing".to_owned(), Value::to_string)
                ));
            }
        }
    }
    let pictures = want.elements.iter().filter(|e| e.drawn.is_some()).count();
    if files.len() != want.files.len() + pictures {
        return Err(format!(
            "`files` has {} entries, not {}",
            files.len(),
            want.files.len() + pictures
        ));
    }
    Ok(())
}

/// The notes on standard error, line by line; a line the contract leaves open may be
/// missing.
pub fn same_notes(want: &[Note], stderr: &[u8]) -> Result<(), String> {
    let text = String::from_utf8_lossy(stderr);
    if !text.is_empty() && !text.ends_with('\n') {
        return Err("standard error does not end with a line break".to_owned());
    }
    let got: Vec<&str> = text.lines().collect();
    // reach[j]: the first `j` lines written can be what the notes so far give.
    let mut reach = vec![false; got.len() + 1];
    reach[0] = true;
    // The furthest line written that some reading explains, and what stood against it.
    let mut far = (0usize, None::<&str>);
    for w in want {
        let mut next = vec![false; got.len() + 1];
        for j in 0..=got.len() {
            if !reach[j] {
                continue;
            }
            if w.optional {
                next[j] = true;
            }
            if j < got.len() && got[j] == w.line {
                next[j + 1] = true;
            } else if !w.optional && j >= far.0 {
                far = (j, Some(w.line.as_str()));
            }
        }
        if !next.iter().any(|r| *r) {
            let (j, line) = far;
            return Err(match got.get(j) {
                Some(g) => format!(
                    "note {} is {g:?}, not {:?}",
                    j + 1,
                    line.unwrap_or_default()
                ),
                None => format!(
                    "{} lines on standard error; missing: {:?}",
                    got.len(),
                    line.unwrap_or_default()
                ),
            });
        }
        reach = next;
    }
    if reach[got.len()] {
        return Ok(());
    }
    let last = reach.iter().rposition(|r| *r).unwrap_or(0);
    Err(format!(
        "{} lines on standard error; line {} is not a note the contract gives: {:?}",
        got.len(),
        last + 1,
        got.get(last).copied().unwrap_or_default()
    ))
}

/// "What holds", third bullet: ids are unique, and every `containerId`, `frameId`,
/// binding `elementId`, `boundElements` id and `fileId` names an element or a file of
/// the scene.
pub fn references(scene: &Value) -> Result<(), String> {
    let els = elements(scene);
    let mut ids: HashSet<&str> = HashSet::new();
    for e in &els {
        let id = e
            .get("id")
            .and_then(Value::as_str)
            .ok_or("an element without a string `id`")?;
        if !ids.insert(id) {
            return Err(format!("the id {id:?} is used twice"));
        }
    }
    let files = scene.get("files").and_then(Value::as_object);
    for e in &els {
        let me = id_of(e);
        for key in ["containerId", "frameId"] {
            if let Some(v) = e.get(key).filter(|v| !v.is_null()) {
                if !v.as_str().is_some_and(|t| ids.contains(t)) {
                    return Err(format!("`{key}` of {me:?} names no element: {v}"));
                }
            }
        }
        for key in ["startBinding", "endBinding"] {
            if let Some(b) = e.get(key).filter(|v| !v.is_null()) {
                let to = b.get("elementId").and_then(Value::as_str);
                if !to.is_some_and(|t| ids.contains(t)) {
                    return Err(format!("`{key}` of {me:?} names no element: {b}"));
                }
            }
        }
        if let Some(list) = e.get("boundElements").and_then(Value::as_array) {
            for b in list {
                let to = b.get("id").and_then(Value::as_str);
                if !to.is_some_and(|t| ids.contains(t)) {
                    return Err(format!(
                        "an entry of `boundElements` of {me:?} names no element: {b}"
                    ));
                }
            }
        }
        if let Some(v) = e.get("fileId").filter(|v| !v.is_null()) {
            let known = v
                .as_str()
                .is_some_and(|t| files.is_some_and(|f| f.contains_key(t)));
            if !known {
                return Err(format!("`fileId` of {me:?} names no file: {v}"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_are_held_to_their_form() {
        assert!(number_forms("{\"a\": 12.5, \"b\": \"1e5 -0\", \"c\": -3}").is_ok());
        assert!(number_forms("{\"a\": 1e2}").is_err());
        assert!(number_forms("{\"a\": 1.2345678}").is_err());
        assert!(number_forms("{\"a\": -0}").is_err());
        assert!(number_forms("{\"a\": -0.0}").is_err());
        assert!(number_forms("{\"a\": -0.5, \"b\": 1.5000000}").is_ok());
    }

    #[test]
    fn members_are_compared_as_the_contract_writes_them() {
        assert!(member(&Want::N(0.125), Some(&json!(0.13))));
        assert!(!member(&Want::N(0.125), Some(&json!(0.12))));
        assert!(!member(&Want::N(0.125), Some(&json!(0.125))));
        assert!(member(&Want::N(3.0), Some(&json!(3.0))));
        assert!(member(&Want::Loose(10.336), Some(&json!(10.33))));
        assert!(!member(&Want::Loose(10.336), Some(&json!(10.336))));
        assert!(member(&Want::Angle(2.345_678_4), Some(&json!(2.345678))));
        assert!(!member(
            &Want::Angle(std::f64::consts::FRAC_PI_2),
            Some(&json!(1.57))
        ));
        assert!(member(&Want::NullOrAbsent, None));
        assert!(!member(&Want::Is(Value::Null), None));
        let bag = Want::Bag(vec![json!({"id": "a"}), json!({"id": "b"})]);
        assert!(member(&bag, Some(&json!([{"id": "b"}, {"id": "a"}]))));
        assert!(!member(&bag, Some(&json!([{"id": "a"}, {"id": "a"}]))));
    }

    #[test]
    fn open_notes_may_be_missing() {
        let n = |line: &str, optional: bool| Note {
            line: line.to_owned(),
            optional,
        };
        let want = [
            n("a", false),
            n("b", true),
            n("c", false),
            n("c", true),
            n("c", false),
        ];
        for ok in [
            "a\nb\nc\nc\nc\n",
            "a\nc\nc\n",
            "a\nb\nc\nc\n",
            "a\nc\nc\nc\n",
        ] {
            assert_eq!(same_notes(&want, ok.as_bytes()), Ok(()), "{ok:?}");
        }
        for bad in [
            "",
            "a\nc\n",
            "a\nb\nb\nc\nc\n",
            "b\nc\nc\n",
            "a\nc\nc\nd\n",
            "a\nc\nc",
            "a\nc\nc\nc\nc\n",
        ] {
            assert!(same_notes(&want, bad.as_bytes()).is_err(), "{bad:?}");
        }
        assert_eq!(same_notes(&[], b""), Ok(()));
        assert!(same_notes(&[], b"x\n").is_err());
    }

    #[test]
    fn dangling_references_are_seen() {
        let ok = json!({"elements": [
            {"id": "a", "boundElements": [{"id": "t", "type": "text"}], "frameId": "f"},
            {"id": "t", "containerId": "a"}, {"id": "f"},
            {"id": "i", "fileId": "i"}], "files": {"i": {}}});
        assert!(references(&ok).is_ok());
        for bad in [
            json!({"elements": [{"id": "a"}, {"id": "a"}]}),
            json!({"elements": [{"id": "a", "containerId": "b"}]}),
            json!({"elements": [{"id": "a", "frameId": "b"}]}),
            json!({"elements": [{"id": "a", "endBinding": {"elementId": "b"}}]}),
            json!({"elements": [{"id": "a", "boundElements": [{"id": "b"}]}]}),
            json!({"elements": [{"id": "a", "fileId": "a"}], "files": {}}),
        ] {
            assert!(references(&bad).is_err(), "{bad}");
        }
    }
}
