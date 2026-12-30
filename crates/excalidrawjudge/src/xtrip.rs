//! The two round-trip rules of the export contract's "What holds", held from the
//! outside: the scenes before and after, without the judge's model of the export.
//!
//! Where the two contracts cannot both hold a member (see the README, "Round trips"),
//! the member is left out of the comparison and nothing else is.

use crate::xcheck::{elements, same_json};
use serde_json::{Map, Value};
use std::collections::HashMap;

type El = Map<String, Value>;

fn text<'a>(e: &'a El, key: &str) -> Option<&'a str> {
    e.get(key).and_then(Value::as_str)
}

fn number(e: &El, key: &str, default: f64) -> f64 {
    e.get(key).and_then(Value::as_f64).unwrap_or(default)
}

fn show(e: &El, key: &str) -> String {
    e.get(key)
        .map_or_else(|| "missing".to_owned(), Value::to_string)
}

fn near(a: f64, b: f64, by: f64) -> bool {
    (a - b).abs() <= by + 1e-9
}

/// Two angles, equal within `by` on the circle.
fn same_angle(a: f64, b: f64, by: f64) -> bool {
    let turn = std::f64::consts::TAU;
    let d = (a - b).rem_euclid(turn);
    d <= by + 1e-9 || turn - d <= by + 1e-9
}

/// The outermost group of an element: the last entry of `groupIds`.
fn outer_group(e: &El) -> Option<&str> {
    e.get("groupIds")
        .and_then(Value::as_array)
        .and_then(|a| a.last())
        .and_then(Value::as_str)
}

fn bound_text(e: &El) -> bool {
    text(e, "type") == Some("text") && e.get("containerId").is_some_and(Value::is_string)
}

/// Whether two lists of elements, taken pairwise by position, are grouped alike:
/// any two share an outermost group in the one exactly when they do in the other.
fn same_grouping(a: &[&El], b: &[&El]) -> Result<(), String> {
    for i in 0..a.len() {
        for j in i + 1..a.len() {
            let together = |x: &El, y: &El| {
                let g = outer_group(x);
                g.is_some() && g == outer_group(y)
            };
            if together(a[i], a[j]) != together(b[i], b[j]) {
                return Err(format!(
                    "{:?} and {:?} are {} one outermost group before and {} after",
                    text(a[i], "id").unwrap_or_default(),
                    text(a[j], "id").unwrap_or_default(),
                    if together(a[i], a[j]) { "in" } else { "not in" },
                    if together(b[i], b[j]) { "in" } else { "not in" },
                ));
            }
        }
    }
    Ok(())
}

/// The import's arrowhead table followed by the export's.
fn head_round_trip(h: &Value) -> Value {
    let Some(h) = h.as_str() else {
        return Value::Null;
    };
    let back = match h {
        "bar" => "bar",
        "circle" | "dot" => "circle",
        "circle_outline" => "circle_outline",
        "triangle" => "triangle",
        "triangle_outline" => "triangle_outline",
        "diamond" => "diamond",
        "diamond_outline" => "diamond_outline",
        "cardinality_one" | "crowfoot_one" => "crowfoot_one",
        "cardinality_many" | "crowfoot_many" => "crowfoot_many",
        "cardinality_one_or_many" | "crowfoot_one_or_many" => "crowfoot_one_or_many",
        "cardinality_exactly_one" => "cardinality_exactly_one",
        "cardinality_zero_or_one" => "cardinality_zero_or_one",
        "cardinality_zero_or_many" => "cardinality_zero_or_many",
        _ => "arrow",
    };
    Value::from(back)
}

/// What a line or arrow of a scene comes back as: a line when both heads come back
/// null, else an arrow. None for other kinds.
fn back_kind(e: &El) -> Option<&'static str> {
    if !matches!(text(e, "type"), Some("line" | "arrow")) {
        return None;
    }
    let none = |key: &str| head_round_trip(e.get(key).unwrap_or(&Value::Null)).is_null();
    Some(if none("startArrowhead") && none("endArrowhead") {
        "line"
    } else {
        "arrow"
    })
}

/// The absolute points of an edge of a scene, turned by its `angle` about the centre
/// of their bounding box (import, "Edges" and ruling 20).
fn turned_points(e: &El) -> Vec<(f64, f64)> {
    let pts = points(e);
    let a = number(e, "angle", 0.0);
    if a == 0.0 || pts.is_empty() {
        return pts;
    }
    let low = |f: fn(&(f64, f64)) -> f64| pts.iter().map(f).fold(f64::INFINITY, f64::min);
    let high = |f: fn(&(f64, f64)) -> f64| pts.iter().map(f).fold(f64::NEG_INFINITY, f64::max);
    let (cx, cy) = (
        (low(|p| p.0) + high(|p| p.0)) / 2.0,
        (low(|p| p.1) + high(|p| p.1)) / 2.0,
    );
    pts.iter()
        .map(|p| {
            let (dx, dy) = (p.0 - cx, p.1 - cy);
            (
                cx + dx * a.cos() - dy * a.sin(),
                cy + dx * a.sin() + dy * a.cos(),
            )
        })
        .collect()
}

fn points(e: &El) -> Vec<(f64, f64)> {
    let (x, y) = (number(e, "x", 0.0), number(e, "y", 0.0));
    e.get("points")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|p| Some((x + p.get(0)?.as_f64()?, y + p.get(1)?.as_f64()?)))
                .collect()
        })
        .unwrap_or_default()
}

fn kept_link(e: &El) -> Value {
    match text(e, "link") {
        Some(l)
            if ["http://", "https://", "mailto:"]
                .iter()
                .any(|p| l.starts_with(p)) =>
        {
            Value::from(l)
        }
        _ => Value::Null,
    }
}

/// "Round trip from Excalidraw": `after` is the export of the import of `before`.
///
/// Held per kind to the members the rule names and the import keeps: for a text the
/// import keeps no stroke width, stroke style or roughness; a bound text comes back
/// under its container's id with `-label`, so it is found by its `containerId` and is
/// not held to its id, seed, box, angle, opacity or link; an image and a frame are held
/// to their id, type, seed, box, angle, opacity (image), link, frame and group.
pub fn scene_round_trip(before: &Value, after: &Value) -> Result<(), String> {
    let s = elements(before);
    let e = elements(after);
    let by_id: HashMap<&str, &El> = e
        .iter()
        .filter_map(|x| Some((text(x, "id")?, *x)))
        .collect();
    let kind_of: HashMap<&str, &str> = s
        .iter()
        .filter_map(|x| Some((text(x, "id")?, text(x, "type")?)))
        .collect();
    // An end of an edge of the scene that the export will attach: bound to a shape
    // that is not a frame.
    let attached = |x: &El, key: &str| {
        x.get(key)
            .and_then(|b| b.get("elementId"))
            .and_then(Value::as_str)
            .is_some_and(|to| {
                Some(to) != text(x, "id")
                    && matches!(
                        kind_of.get(to).copied(),
                        Some("rectangle" | "ellipse" | "diamond" | "image" | "text")
                    )
            })
    };
    let mut cells_before: Vec<&El> = Vec::new();
    let mut cells_after: Vec<&El> = Vec::new();
    for x in &s {
        let id = text(x, "id").unwrap_or_default();
        let kind = text(x, "type").unwrap_or_default();
        let fail = |what: String| Err(format!("{kind} {id:?}: {what}"));
        let same = |y: &El, key: &str| -> Result<(), String> {
            let (a, b) = (x.get(key), y.get(key));
            let equal = match (a, b) {
                (Some(a), Some(b)) => match (a.as_f64(), b.as_f64()) {
                    (Some(p), Some(q)) => near(
                        p,
                        q,
                        if matches!(key, "x" | "y" | "width" | "height") {
                            0.03
                        } else {
                            0.01
                        },
                    ),
                    _ => same_json(a, b),
                },
                _ => false,
            };
            if equal {
                Ok(())
            } else {
                Err(format!(
                    "{kind} {id:?}: `{key}` was {} and comes back {}",
                    show(x, key),
                    show(y, key)
                ))
            }
        };
        if bound_text(x) {
            let holder = text(x, "containerId").unwrap_or_default();
            // The text of an edge that comes back as a line comes back free, under the
            // line's id with `-label`.
            let free = s
                .iter()
                .find(|c| text(c, "id") == Some(holder))
                .is_some_and(|c| back_kind(c) == Some("line"));
            let found = if free {
                let label = format!("{holder}-label");
                e.iter().find(|y| {
                    text(y, "type") == Some("text")
                        && text(y, "id") == Some(label.as_str())
                        && y.get("containerId").is_none_or(Value::is_null)
                })
            } else {
                e.iter().find(|y| {
                    text(y, "type") == Some("text") && text(y, "containerId") == Some(holder)
                })
            };
            let Some(y) = found else {
                return fail(if free {
                    format!("no free text of the line {holder:?} comes back")
                } else {
                    format!("no text bound to {holder:?} comes back")
                });
            };
            for key in ["text", "fontSize", "fontFamily", "strokeColor"] {
                same(y, key)?;
            }
            continue;
        }
        let Some(y) = by_id.get(id).copied() else {
            return fail("no element with this id comes back".to_owned());
        };
        let back = text(y, "type").unwrap_or_default();
        if kind == "freedraw" {
            if back != "line" {
                return fail(format!("comes back as {back}, not as a line"));
            }
            continue;
        }
        let want_kind = back_kind(x).unwrap_or(kind);
        if back != want_kind {
            return fail(format!("comes back as {back}, not as {want_kind}"));
        }
        if let Some(seed) = x.get("seed").and_then(Value::as_f64) {
            if seed.fract() == 0.0 && (0.0..=9_007_199_254_740_992.0).contains(&seed) {
                same(y, "seed")?;
            }
        }
        if !same_json(&kept_link(x), y.get("link").unwrap_or(&Value::Null)) {
            return fail(format!(
                "`link` was {} and comes back {}",
                show(x, "link"),
                show(y, "link")
            ));
        }
        same(y, "frameId")?;
        let edge = matches!(kind, "line" | "arrow");
        // A turned edge comes back with `angle` 0 and its points turned.
        let turned = if edge { 0.0 } else { number(x, "angle", 0.0) };
        if !same_angle(turned, number(y, "angle", 0.0), 0.0002) {
            return fail(format!(
                "`angle` was {} and comes back {}",
                show(x, "angle"),
                show(y, "angle")
            ));
        }
        if !edge {
            for key in ["x", "y", "width", "height"] {
                same(y, key)?;
            }
        }
        match kind {
            "rectangle" | "ellipse" | "diamond" => {
                for key in [
                    "strokeColor",
                    "backgroundColor",
                    "strokeWidth",
                    "strokeStyle",
                    "roughness",
                    "opacity",
                ] {
                    same(y, key)?;
                }
                if text(x, "backgroundColor") != Some("transparent") {
                    same(y, "fillStyle")?;
                }
            }
            "text" => {
                for key in ["strokeColor", "opacity", "text", "fontSize", "fontFamily"] {
                    same(y, key)?;
                }
                if y.get("containerId").is_some_and(|c| !c.is_null()) {
                    return fail(format!(
                        "comes back with `containerId` {}",
                        show(y, "containerId")
                    ));
                }
            }
            "line" | "arrow" => {
                for key in [
                    "strokeColor",
                    "strokeWidth",
                    "strokeStyle",
                    "roughness",
                    "opacity",
                ] {
                    same(y, key)?;
                }
                for key in ["startArrowhead", "endArrowhead"] {
                    let want = head_round_trip(x.get(key).unwrap_or(&Value::Null));
                    if !same_json(&want, y.get(key).unwrap_or(&Value::Null)) {
                        return fail(format!(
                            "`{key}` was {} and comes back {}, not {want}",
                            show(x, key),
                            show(y, key)
                        ));
                    }
                }
                let (p, q) = (turned_points(x), points(y));
                let ends = [attached(x, "startBinding"), attached(x, "endBinding")];
                if p.len() != q.len() || p.is_empty() {
                    return fail(format!("{} points come back as {}", p.len(), q.len()));
                }
                let last = p.len() - 1;
                for (i, (a, b)) in p.iter().zip(&q).enumerate() {
                    if (i == 0 && ends[0]) || (i == last && ends[1]) {
                        continue;
                    }
                    if !near(a.0, b.0, 0.03) || !near(a.1, b.1, 0.03) {
                        return fail(format!(
                            "point {} was at {},{} and comes back at {},{}",
                            i + 1,
                            a.0,
                            a.1,
                            b.0,
                            b.1
                        ));
                    }
                }
                if !ends[0] && !ends[1] && number(x, "angle", 0.0) == 0.0 {
                    for key in ["x", "y", "width", "height"] {
                        same(y, key)?;
                    }
                }
            }
            "image" => same(y, "opacity")?,
            _ => {}
        }
        if kind != "frame" {
            cells_before.push(x);
            cells_after.push(y);
        }
    }
    same_grouping(&cells_before, &cells_after)
}

/// What the judge's model knows of a page that the round trip to Excalidraw needs.
#[derive(Clone, Debug, Default)]
pub struct Known {
    /// The ids of the drawn shapes' elements: their boxes agree within 0.03.
    pub drawn: Vec<String>,
    /// The ids of the edges attached to a drawn shape and of their texts. The first
    /// export clips them at the cell's box; in the second the cell is an image shape
    /// whose box is the element's, so their ends and places are not compared.
    pub loose: Vec<String>,
}

/// "Round trip to Excalidraw": `first` is the export of a page, `second` the export of
/// the import of `first`.
///
/// The same elements with the same members, taken as sets by id (ruling 17), except:
/// places and sizes within 0.01 and `angle` within 0.0002; `groupIds` as outermost
/// groups; `fillStyle` of an element whose background is transparent; `textAlign` and
/// `verticalAlign` of an arrow's text; `boundElements` in any order.
pub fn page_round_trip(first: &Value, second: &Value, known: &Known) -> Result<(), String> {
    for key in ["type", "version", "source", "appState", "files"] {
        let (a, b) = (first.get(key), second.get(key));
        if !matches!((a, b), (Some(a), Some(b)) if same_json(a, b)) {
            return Err(format!(
                "the scene's `{key}` is {} in the first export and {} in the second",
                a.map_or_else(|| "missing".to_owned(), Value::to_string),
                b.map_or_else(|| "missing".to_owned(), Value::to_string)
            ));
        }
    }
    let a = elements(first);
    let b = elements(second);
    let ids = |l: &[&El]| {
        l.iter()
            .map(|e| text(e, "id").unwrap_or("?"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    if a.len() != b.len() {
        return Err(format!(
            "{} elements in the first export and {} in the second (first: {}; second: {})",
            a.len(),
            b.len(),
            ids(&a),
            ids(&b)
        ));
    }
    // As sets by id, not by order (ruling 17).
    let second_by_id: HashMap<&str, &El> = b
        .iter()
        .filter_map(|y| Some((text(y, "id")?, *y)))
        .collect();
    if second_by_id.len() != b.len() {
        return Err(format!("an id twice in the second export ({})", ids(&b)));
    }
    let mut paired: Vec<&El> = Vec::new();
    let arrows: Vec<&str> = a
        .iter()
        .filter(|e| text(e, "type") == Some("arrow"))
        .filter_map(|e| text(e, "id"))
        .collect();
    for x in &a {
        let id = text(x, "id").unwrap_or_default();
        let Some(y) = second_by_id.get(id) else {
            return Err(format!(
                "no element {id:?} in the second export (first: {}; second: {})",
                ids(&a),
                ids(&b)
            ));
        };
        paired.push(y);
        let arrow_text =
            bound_text(x) && text(x, "containerId").is_some_and(|c| arrows.contains(&c));
        let drawn = known.drawn.iter().any(|d| d == id);
        let loose = known.loose.iter().any(|l| l == id);
        if drawn && text(y, "type") != Some("image") {
            return Err(format!(
                "the drawn shape {id:?} comes back as {}, not as an image",
                show(y, "type")
            ));
        }
        let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
        keys.sort();
        keys.dedup();
        for key in keys {
            let (p, q) = (x.get(key), y.get(key));
            let equal = match (key.as_str(), p, q) {
                ("groupIds", Some(_), Some(_)) => true,
                ("fillStyle", Some(_), Some(_))
                    if text(x, "backgroundColor") == Some("transparent") =>
                {
                    true
                }
                ("textAlign" | "verticalAlign", Some(_), Some(_)) if arrow_text => true,
                ("x" | "y" | "width" | "height" | "points", Some(_), Some(_)) if loose => true,
                ("x" | "y" | "width" | "height", Some(p), Some(q)) => {
                    let by = if drawn { 0.03 } else { 0.01 };
                    matches!((p.as_f64(), q.as_f64()), (Some(p), Some(q)) if near(p, q, by))
                }
                ("angle", Some(p), Some(q)) => {
                    matches!((p.as_f64(), q.as_f64()), (Some(p), Some(q)) if same_angle(p, q, 0.0002))
                }
                ("points", Some(p), Some(q)) => match (p.as_array(), q.as_array()) {
                    (Some(p), Some(q)) => {
                        p.len() == q.len()
                            && p.iter().zip(q).all(|(m, n)| {
                                (0..2).all(|i| {
                                    matches!(
                                        (m.get(i).and_then(Value::as_f64), n.get(i).and_then(Value::as_f64)),
                                        (Some(m), Some(n)) if near(m, n, 0.01)
                                    )
                                })
                            })
                    }
                    _ => false,
                },
                ("boundElements", Some(p), Some(q)) => match (p.as_array(), q.as_array()) {
                    (Some(p), Some(q)) => {
                        p.len() == q.len()
                            && p.iter().all(|m| q.iter().any(|n| same_json(m, n)))
                            && q.iter().all(|n| p.iter().any(|m| same_json(m, n)))
                    }
                    _ => false,
                },
                (_, Some(p), Some(q)) => same_json(p, q),
                _ => false,
            };
            if !equal {
                return Err(format!(
                    "{} {id:?}: `{key}` is {} in the first export and {} in the second",
                    text(x, "type").unwrap_or_default(),
                    show(x, key),
                    show(y, key)
                ));
            }
        }
        if bound_text(x) != bound_text(y) {
            return Err(format!("text {id:?} is bound in one export only"));
        }
    }
    // Pairs by position, so both lists drop the same places.
    let keep: Vec<bool> = a.iter().map(|e| !bound_text(e)).collect();
    let pick = |l: &Vec<&El>| -> Vec<usize> { (0..l.len()).filter(|i| keep[*i]).collect() };
    let fa: Vec<&El> = pick(&a).into_iter().map(|i| a[i]).collect();
    let fb: Vec<&El> = pick(&paired).into_iter().map(|i| paired[i]).collect();
    same_grouping(&fa, &fb)?;
    // A bound text is grouped as its container is.
    for l in [&a, &b] {
        for t in l.iter().filter(|e| bound_text(e)) {
            let holder = text(t, "containerId").unwrap_or_default();
            let Some(c) = l.iter().find(|e| text(e, "id") == Some(holder)) else {
                continue;
            };
            if outer_group(t) != outer_group(c) {
                return Err(format!(
                    "the text bound to {holder:?} is not in its container's outermost group"
                ));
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
    fn angles_are_compared_on_the_circle() {
        assert!(same_angle(0.0, std::f64::consts::TAU - 0.0000003, 0.0002));
        assert!(same_angle(1.0, 1.00015, 0.0002));
        assert!(!same_angle(1.0, 1.001, 0.0002));
    }

    #[test]
    fn grouping_is_compared_as_a_partition() {
        let a = json!([{"id": "a", "groupIds": ["g"]}, {"id": "b", "groupIds": ["h", "g"]}, {"id": "c", "groupIds": []}]);
        let b = json!([{"id": "a", "groupIds": ["x1"]}, {"id": "b", "groupIds": ["x1"]}, {"id": "c", "groupIds": []}]);
        let c = json!([{"id": "a", "groupIds": ["x1"]}, {"id": "b", "groupIds": []}, {"id": "c", "groupIds": []}]);
        let list = |v: &Value| -> Vec<El> {
            v.as_array()
                .map(|a| a.iter().filter_map(|e| e.as_object().cloned()).collect())
                .unwrap_or_default()
        };
        let (a, b, c) = (list(&a), list(&b), list(&c));
        fn r(l: &[El]) -> Vec<&El> {
            l.iter().collect()
        }
        assert!(same_grouping(&r(&a), &r(&b)).is_ok());
        assert!(same_grouping(&r(&a), &r(&c)).is_err());
    }
}
