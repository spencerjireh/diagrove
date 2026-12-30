//! The picture of a drawn shape (07 "Contract (M6, fourth round): shapes as images"):
//! its entry in `files`, the SVG document inside it and the box of its element, held
//! from the outside. What the picture shows is not looked at.

use crate::xmodel::{Drawn, PICTURE_LIMIT};
use base64::Engine as _;
use serde_json::{Map, Value};
use std::collections::HashSet;

const SVG: &str = "http://www.w3.org/2000/svg";
const XLINK: &str = "http://www.w3.org/1999/xlink";
const DRAWING: [&str; 9] = [
    "path", "rect", "ellipse", "circle", "line", "polyline", "polygon", "text", "image",
];

/// The picture inside an entry of `files`: `image/svg+xml`, and a data URL in base64
/// with padding.
pub fn file_picture(id: &str, entry: &Value) -> Result<Vec<u8>, String> {
    let m = entry
        .as_object()
        .ok_or_else(|| format!("`files[{id:?}]` is not an object"))?;
    let field = |key: &str, want: &Value| match m.get(key) {
        Some(v) if crate::xcheck::same_json(v, want) => Ok(()),
        Some(v) => Err(format!("`files[{id:?}].{key}` is {v}, not {want}")),
        None => Err(format!("`files[{id:?}]` has no `{key}`")),
    };
    field("id", &Value::from(id))?;
    field("mimeType", &Value::from("image/svg+xml"))?;
    field("created", &Value::from(1))?;
    let url = m
        .get("dataURL")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("`files[{id:?}].dataURL` is not a text"))?;
    let data = url
        .strip_prefix("data:image/svg+xml;base64,")
        .ok_or_else(|| {
            format!(
                "`files[{id:?}].dataURL` does not start with data:image/svg+xml;base64, ({:?})",
                url.chars().take(48).collect::<String>()
            )
        })?;
    if data.len() % 4 != 0 {
        return Err(format!(
            "`files[{id:?}].dataURL`: the base64 has no padding ({} characters)",
            data.len()
        ));
    }
    base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|e| format!("`files[{id:?}].dataURL` is not base64 with padding: {e}"))
}

fn plain_number(s: &str) -> Option<f64> {
    let ok = !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+' | b'e' | b'E'));
    if !ok {
        return None;
    }
    s.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.01 + 1e-9
}

/// What stands inside each `url(...)` of a text.
fn urls(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find("url(") {
        let start = from + at + 4;
        let end = text[start..].find(')').map_or(text.len(), |e| start + e);
        let inner = text[start..end]
            .trim()
            .trim_matches(|c| c == '"' || c == '\'')
            .trim();
        out.push(inner.to_owned());
        from = end.min(text.len());
        if from >= text.len() {
            break;
        }
    }
    out
}

/// A reference stays inside the picture: `#id` naming an id of it, or a `data:` URL.
fn inside(what: &str, target: &str, ids: &HashSet<&str>) -> Result<(), String> {
    let t = target.trim();
    if t.len() >= 5 && t[..5].eq_ignore_ascii_case("data:") {
        return Ok(());
    }
    match t.strip_prefix('#') {
        Some(id) if ids.contains(id) => Ok(()),
        Some(id) => Err(format!(
            "the picture's {what} names {id:?}, which is no id of the picture"
        )),
        None => Err(format!(
            "the picture's {what} leaves the document: {:?}",
            t.chars().take(80).collect::<String>()
        )),
    }
}

/// "The picture": one SVG document that stands alone and draws something, of the
/// element's size.
pub fn picture(bytes: &[u8], width: f64, height: f64) -> Result<(), String> {
    if bytes.len() > PICTURE_LIMIT {
        return Err(format!("the picture has {} bytes, above 2 MB", bytes.len()));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "the picture is not UTF-8".to_owned())?;
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..roxmltree::ParsingOptions::default()
    };
    let doc = roxmltree::Document::parse_with_options(text, options)
        .map_err(|e| format!("the picture is not well-formed XML: {e}"))?;
    let root = doc.root_element();
    if root.tag_name().name() != "svg" || root.tag_name().namespace() != Some(SVG) {
        return Err(format!(
            "the picture's root is {:?} in the namespace {:?}, not svg in the SVG namespace",
            root.tag_name().name(),
            root.tag_name().namespace().unwrap_or("")
        ));
    }
    for (key, want) in [("width", width), ("height", height)] {
        let v = root
            .attribute(key)
            .ok_or_else(|| format!("the picture's root has no `{key}`"))?;
        let n = plain_number(v.trim())
            .ok_or_else(|| format!("the picture's `{key}` is {v:?}, not a plain number"))?;
        if !near(n, want) {
            return Err(format!(
                "the picture's `{key}` is {v}, and the element's is {want}"
            ));
        }
    }
    let view = root
        .attribute("viewBox")
        .ok_or("the picture's root has no `viewBox`")?;
    let parts: Vec<Option<f64>> = view
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|p| !p.is_empty())
        .map(plain_number)
        .collect();
    match parts.as_slice() {
        [Some(_), Some(_), Some(w), Some(h)] if near(*w, width) && near(*h, height) => {}
        _ => {
            return Err(format!(
                "the picture's `viewBox` is {view:?}, and the element is {width} by {height}"
            ))
        }
    }
    let ids: HashSet<&str> = doc
        .descendants()
        .filter(roxmltree::Node::is_element)
        .filter_map(|n| n.attribute("id"))
        .collect();
    let mut draws = false;
    for n in doc.descendants().filter(roxmltree::Node::is_element) {
        let name = n.tag_name().name();
        if name == "script" || name == "foreignObject" {
            return Err(format!("the picture has a `{name}` element"));
        }
        if n.tag_name().namespace() == Some(SVG) && DRAWING.contains(&name) {
            draws = true;
        }
        for a in n.attributes() {
            let key = a.name();
            if key.len() >= 2 && key[..2].eq_ignore_ascii_case("on") {
                return Err(format!(
                    "the picture has the event attribute `{key}` on `{name}`"
                ));
            }
            if key == "href" && matches!(a.namespace(), None | Some(XLINK)) {
                let what = if a.namespace().is_some() {
                    "`xlink:href`"
                } else {
                    "`href`"
                };
                inside(what, a.value(), &ids)?;
            }
            for u in urls(a.value()) {
                inside(&format!("`url(...)` in `{key}`"), &u, &ids)?;
            }
        }
        if name == "style" {
            let css: String = n
                .descendants()
                .filter(roxmltree::Node::is_text)
                .filter_map(|t| t.text())
                .collect();
            for u in urls(&css) {
                inside("`url(...)` in a style sheet", &u, &ids)?;
            }
        }
    }
    if !draws {
        return Err("the picture draws nothing: no path, rect, ellipse, circle, line, polyline, polygon, text or image".to_owned());
    }
    Ok(())
}

fn two_decimals(v: f64) -> bool {
    ((v * 100.0).round() / 100.0 - v).abs() < 1e-9
}

/// "The element": the box contains the cell's box, is at most 4096 wider or higher,
/// and turns with the cell. Gives the element's width and height.
pub fn element_box(d: &Drawn, got: &Map<String, Value>) -> Result<(f64, f64), String> {
    let mut b = [0.0f64; 4];
    for (i, key) in ["x", "y", "width", "height"].iter().enumerate() {
        let v = got
            .get(*key)
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("`{key}` is not a number"))?;
        if !two_decimals(v) {
            return Err(format!("`{key}` is {v}, not rounded to two decimals"));
        }
        b[i] = v;
    }
    let c = d.cell;
    for (i, key) in [(2, "width"), (3, "height")] {
        if b[i] > c[i] + 4096.0 + 0.01 + 1e-9 {
            return Err(format!(
                "`{key}` is {}, more than 4096 above the cell's {}",
                b[i], c[i]
            ));
        }
    }
    // The box before turning: the centre of the written box, turned back about the
    // centre of the cell's box.
    let centre = (c[0] + c[2] / 2.0, c[1] + c[3] / 2.0);
    let (dx, dy) = (b[0] + b[2] / 2.0 - centre.0, b[1] + b[3] / 2.0 - centre.1);
    let off_centre = dx.abs() > 0.011 || dy.abs() > 0.011;
    let turned = d.angle.abs() > 1e-9 && off_centre;
    let (ux, uy) = if turned {
        let a = -d.angle;
        (
            centre.0 + dx * a.cos() - dy * a.sin(),
            centre.1 + dx * a.sin() + dy * a.cos(),
        )
    } else {
        (centre.0 + dx, centre.1 + dy)
    };
    // A box that was moved and rounded again is given the rounding's room.
    let by = if turned { 0.02 } else { 0.01 } + 1e-9;
    let before = [ux - b[2] / 2.0, uy - b[3] / 2.0, b[2], b[3]];
    let sides = [
        ("left", before[0] <= c[0] + by),
        ("top", before[1] <= c[1] + by),
        ("right", before[0] + before[2] >= c[0] + c[2] - by),
        ("bottom", before[1] + before[3] >= c[1] + c[3] - by),
    ];
    if let Some((side, _)) = sides.iter().find(|(_, ok)| !ok) {
        return Err(format!(
            "the box {},{} {}x{}{} does not contain the cell's box {},{} {}x{} (its {side} side lies inside)",
            b[0],
            b[1],
            b[2],
            b[3],
            if turned {
                format!(
                    ", which before the turn is at {:.2},{:.2},",
                    before[0], before[1]
                )
            } else {
                String::new()
            },
            c[0],
            c[1],
            c[2],
            c[3]
        ));
    }
    Ok((b[2], b[3]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const GOOD: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"20.5\" viewBox=\"0 0 10 20.5\"><defs><clipPath id=\"c\"><rect width=\"1\" height=\"1\"/></clipPath></defs><path d=\"M0 0\" clip-path=\"url(#c)\"/><image href=\"data:image/png;base64,AA==\"/></svg>";

    fn with(extra: &str) -> String {
        GOOD.replace("</svg>", &format!("{extra}</svg>"))
    }

    #[test]
    fn a_picture_that_stands_alone_passes() {
        assert_eq!(picture(GOOD.as_bytes(), 10.0, 20.5), Ok(()));
        assert_eq!(picture(GOOD.as_bytes(), 10.01, 20.49), Ok(()));
        let prefixed = "<s:svg xmlns:s=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"1\" height=\"1\" viewBox=\"0,0,1,1\"><s:rect id=\"r\"/><s:use xlink:href=\"#r\" fill=\"url( '#r' )\"/></s:svg>";
        assert_eq!(picture(prefixed.as_bytes(), 1.0, 1.0), Ok(()));
    }

    #[test]
    fn what_the_contract_forbids_is_seen() {
        let bad = [
            GOOD.replace("</svg>", ""),
            GOOD.replace(" xmlns=\"http://www.w3.org/2000/svg\"", ""),
            GOOD.replace("svg", "g"),
            GOOD.replace("width=\"10\"", "width=\"10px\""),
            GOOD.replace("width=\"10\" ", ""),
            GOOD.replace("height=\"20.5\"", "height=\"21\""),
            GOOD.replace(" viewBox=\"0 0 10 20.5\"", ""),
            GOOD.replace("viewBox=\"0 0 10 20.5\"", "viewBox=\"0 0 9 20.5\""),
            GOOD.replace("viewBox=\"0 0 10 20.5\"", "viewBox=\"0 0 10\""),
            with("<script/>"),
            with("<foreignObject/>"),
            with("<g onclick=\"x\"/>"),
            with("<g ONLOAD=\"x\"/>"),
            with("<image href=\"https://example.org/a.png\"/>"),
            with("<image href=\"a.png\"/>"),
            with("<use href=\"#nothing\"/>"),
            with("<use xmlns:x=\"http://www.w3.org/1999/xlink\" x:href=\"//example.org\"/>"),
            with("<rect fill=\"url(#nothing)\"/>"),
            with("<rect style=\"fill: URL( 'http://example.org/#a' )\"/>"),
            with("<style>@import url(x.css);</style>"),
            GOOD.replace("<path d=\"M0 0\" clip-path=\"url(#c)\"/><image href=\"data:image/png;base64,AA==\"/>", "<g/>")
                .replace("<rect width=\"1\" height=\"1\"/>", ""),
        ];
        for b in bad {
            assert!(picture(b.as_bytes(), 10.0, 20.5).is_err(), "{b}");
        }
        assert!(picture(&[0xff, 0xfe], 1.0, 1.0).is_err());
        let big = with(&format!("<!--{}-->", "x".repeat(PICTURE_LIMIT)));
        assert!(picture(big.as_bytes(), 10.0, 20.5).is_err());
    }

    #[test]
    fn the_file_entry_is_held_to_its_form() {
        let url =
            |d: &str| json!({"id": "a", "mimeType": "image/svg+xml", "dataURL": d, "created": 1});
        assert_eq!(
            file_picture("a", &url("data:image/svg+xml;base64,PHN2Zy8+")),
            Ok(b"<svg/>".to_vec())
        );
        for bad in [
            url("data:image/svg+xml;base64,PHN2Zy8"),
            url("data:image/svg+xml,PHN2Zy8+"),
            url("data:image/svg+xml;utf8,<svg/>"),
            url("data:image/svg+xml;base64,PHN2_y8+"),
            json!({"id": "b", "mimeType": "image/svg+xml", "dataURL": "data:image/svg+xml;base64,PHN2Zy8+", "created": 1}),
            json!({"id": "a", "mimeType": "image/svg", "dataURL": "data:image/svg+xml;base64,PHN2Zy8+", "created": 1}),
            json!({"id": "a", "mimeType": "image/svg+xml", "dataURL": "data:image/svg+xml;base64,PHN2Zy8+", "created": 0}),
        ] {
            assert!(file_picture("a", &bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_box_contains_the_cell_and_turns_with_it() {
        let d = |angle: f64| Drawn {
            cell: [10.0, 20.0, 100.0, 40.0],
            angle,
            svg: String::new(),
        };
        let el = |x: f64, y: f64, w: f64, h: f64| {
            json!({"x": x, "y": y, "width": w, "height": h})
                .as_object()
                .cloned()
                .unwrap_or_default()
        };
        assert!(element_box(&d(0.0), &el(10.0, 20.0, 100.0, 40.0)).is_ok());
        assert!(element_box(&d(0.0), &el(9.5, 19.5, 101.0, 41.0)).is_ok());
        assert!(element_box(&d(0.0), &el(10.01, 20.0, 99.98, 40.0)).is_ok());
        assert!(element_box(&d(0.0), &el(10.5, 20.0, 100.0, 40.0)).is_err());
        assert!(element_box(&d(0.0), &el(10.0, 20.0, 99.0, 40.0)).is_err());
        assert!(element_box(&d(0.0), &el(10.0, 20.0, 100.0, 4200.0)).is_err());
        assert!(element_box(&d(0.0), &el(10.0, 20.0, 100.0, 4136.0)).is_ok());
        assert!(element_box(&d(0.0), &el(10.005, 20.0, 100.0, 40.0)).is_err());
        // Room for a label of 30 below, turned a quarter: the picture's centre lies 15
        // below the cell's centre before the turn, so 15 to its left after it.
        let quarter = std::f64::consts::FRAC_PI_2;
        assert!(element_box(&d(quarter), &el(-5.0, 5.0, 100.0, 70.0)).is_ok());
        assert!(element_box(&d(quarter), &el(10.0, 20.0, 100.0, 70.0)).is_err());
        // Moved the other way, it is the box of a picture with that room above the
        // cell: from the outside the two are one.
        assert!(element_box(&d(quarter), &el(25.0, 5.0, 100.0, 70.0)).is_ok());
        // An eighth of a turn tells them apart.
        let eighth = std::f64::consts::FRAC_PI_4;
        assert!(element_box(&d(eighth), &el(-0.61, 15.61, 100.0, 70.0)).is_ok());
        assert!(element_box(&d(eighth), &el(10.0, 20.0, 100.0, 70.0)).is_err());
        assert!(element_box(&d(eighth), &el(20.61, 15.61, 100.0, 70.0)).is_err());
        // Centred on the cell's box: nothing to move.
        assert!(element_box(&d(1.0), &el(9.0, 19.0, 102.0, 42.0)).is_ok());
    }
}
