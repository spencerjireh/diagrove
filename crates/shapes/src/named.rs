// Named styles from jgraph/drawio src/main/webapp/styles/default.xml, applied as
// mxgraph/src/view/mxStylesheet.js (getCellStyle) does, at
// 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: rewritten as a Rust table for Diagrove.

//! The named styles of draw.io's default stylesheet: a style token such as
//! `swimlane` or `text` stands for a set of key defaults.

use std::borrow::Cow;

use diagrove_style::Style;

const TEXT: &[(&str, &str)] = &[
    ("fillColor", "none"),
    ("gradientColor", "none"),
    ("strokeColor", "none"),
    ("align", "left"),
    ("verticalAlign", "top"),
];
const LABEL: &[(&str, &str)] = &[
    ("fontStyle", "1"),
    ("align", "left"),
    ("verticalAlign", "middle"),
    ("spacing", "2"),
    ("spacingLeft", "52"),
    ("imageWidth", "42"),
    ("imageHeight", "42"),
    ("rounded", "1"),
];
const IMAGE: &[(&str, &str)] = &[
    ("shape", "image"),
    ("labelBackgroundColor", "default"),
    ("verticalAlign", "top"),
    ("verticalLabelPosition", "bottom"),
];
const FANCY: &[(&str, &str)] = &[("shadow", "1"), ("glass", "1")];

/// The defaults of one named style, outermost base first.
fn layers(token: &str) -> Option<[&'static [(&'static str, &'static str)]; 2]> {
    const NONE: &[(&str, &str)] = &[];
    Some(match token {
        "text" => [TEXT, NONE],
        "edgeLabel" => [
            TEXT,
            &[("labelBackgroundColor", "default"), ("fontSize", "11")],
        ],
        "label" => [LABEL, NONE],
        "icon" => [
            LABEL,
            &[
                ("align", "center"),
                ("imageAlign", "center"),
                ("verticalLabelPosition", "bottom"),
                ("verticalAlign", "top"),
                ("labelBackgroundColor", "default"),
                ("spacing", "0"),
                ("spacingLeft", "0"),
                ("spacingTop", "6"),
                ("fontStyle", "0"),
                ("imageWidth", "48"),
                ("imageHeight", "48"),
            ],
        ],
        "swimlane" => [
            &[
                ("shape", "swimlane"),
                ("fontSize", "12"),
                ("fontStyle", "1"),
                ("startSize", "23"),
            ],
            NONE,
        ],
        "group" => [
            &[
                ("verticalAlign", "top"),
                ("fillColor", "none"),
                ("strokeColor", "none"),
                ("gradientColor", "none"),
                ("pointerEvents", "0"),
            ],
            NONE,
        ],
        "ellipse" => [
            &[("shape", "ellipse"), ("perimeter", "ellipsePerimeter")],
            NONE,
        ],
        "rhombus" => [
            &[("shape", "rhombus"), ("perimeter", "rhombusPerimeter")],
            NONE,
        ],
        "triangle" => [
            &[("shape", "triangle"), ("perimeter", "trianglePerimeter")],
            NONE,
        ],
        "line" => [
            &[
                ("shape", "line"),
                ("strokeWidth", "4"),
                ("labelBackgroundColor", "default"),
                ("verticalAlign", "top"),
                ("spacingTop", "8"),
            ],
            NONE,
        ],
        "image" => [IMAGE, NONE],
        "roundImage" => [IMAGE, &[("perimeter", "ellipsePerimeter")]],
        "rhombusImage" => [IMAGE, &[("perimeter", "rhombusPerimeter")]],
        "arrow" => [
            &[
                ("shape", "arrow"),
                ("edgeStyle", "none"),
                ("fillColor", "default"),
            ],
            NONE,
        ],
        "fancy" => [FANCY, NONE],
        _ => {
            let (fancy, name) = match token.strip_prefix("plain-") {
                Some(name) => (false, name),
                None => (true, token),
            };
            let colors: &[(&str, &str)] = match name {
                "gray" => &[
                    ("gradientColor", "#B3B3B3"),
                    ("fillColor", "#F5F5F5"),
                    ("strokeColor", "#666666"),
                ],
                "blue" => &[
                    ("gradientColor", "#7EA6E0"),
                    ("fillColor", "#DAE8FC"),
                    ("strokeColor", "#6C8EBF"),
                ],
                "green" => &[
                    ("gradientColor", "#97D077"),
                    ("fillColor", "#D5E8D4"),
                    ("strokeColor", "#82B366"),
                ],
                "turquoise" => &[
                    ("gradientColor", "#67AB9F"),
                    ("fillColor", "#D5E8D4"),
                    ("strokeColor", "#6A9153"),
                ],
                "yellow" => &[
                    ("gradientColor", "#FFD966"),
                    ("fillColor", "#FFF2CC"),
                    ("strokeColor", "#D6B656"),
                ],
                "orange" => &[
                    ("gradientColor", "#FFA500"),
                    ("fillColor", "#FFCD28"),
                    ("strokeColor", "#D79B00"),
                ],
                "red" => &[
                    ("gradientColor", "#EA6B66"),
                    ("fillColor", "#F8CECC"),
                    ("strokeColor", "#B85450"),
                ],
                "pink" => &[
                    ("gradientColor", "#B5739D"),
                    ("fillColor", "#E6D0DE"),
                    ("strokeColor", "#996185"),
                ],
                "purple" => &[
                    ("gradientColor", "#8C6C9C"),
                    ("fillColor", "#E1D5E7"),
                    ("strokeColor", "#9673A6"),
                ],
                _ => return None,
            };
            [if fancy { FANCY } else { NONE }, colors]
        }
    })
}

/// The value a named style gives `key`, if `token` is a named style that sets it.
pub fn named_default(token: &str, key: &str) -> Option<&'static str> {
    let layers = layers(token)?;
    layers
        .iter()
        .rev()
        .find_map(|layer| layer.iter().rev().find(|(k, _)| *k == key).map(|(_, v)| *v))
}

/// `style` with the defaults of its named-style tokens written out as keys. Later
/// tokens override earlier ones and the style's own keys override both, as in
/// mxStylesheet.getCellStyle. Borrowed unchanged when no token is a named style.
pub fn resolve_named(style: &Style) -> Cow<'_, Style> {
    let mut defaults: Vec<(&'static str, &'static str)> = Vec::new();
    for token in style.tokens() {
        let Some(layers) = layers(token) else {
            continue;
        };
        for (key, value) in layers.iter().flat_map(|layer| layer.iter()) {
            match defaults.iter_mut().find(|(k, _)| k == key) {
                Some(entry) => entry.1 = value,
                None => defaults.push((key, value)),
            }
        }
    }
    defaults.retain(|(key, _)| style.get(key).is_none());
    if defaults.is_empty() {
        return Cow::Borrowed(style);
    }
    let mut resolved = style.clone();
    for (key, value) in defaults {
        resolved.set(key, value);
    }
    Cow::Owned(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_expand_and_own_keys_win() {
        let s = Style::parse("swimlane;html=1;startSize=30;");
        let r = resolve_named(&s);
        assert_eq!(r.get("startSize"), Some("30"));
        assert_eq!(r.get("shape"), Some("swimlane"));
        assert_eq!(r.get("fontStyle"), Some("1"));

        let s = Style::parse("text;html=1;");
        assert_eq!(resolve_named(&s).get("strokeColor"), Some("none"));

        // Later tokens override earlier ones; `icon` extends `label`.
        let s = Style::parse("label;icon;");
        let r = resolve_named(&s);
        assert_eq!(r.get("imageWidth"), Some("48"));
        assert_eq!(r.get("rounded"), Some("1"));

        let s = Style::parse("rounded=0;whiteSpace=wrap;");
        assert!(matches!(resolve_named(&s), Cow::Borrowed(_)));
        assert_eq!(named_default("line", "strokeWidth"), Some("4"));
        assert_eq!(named_default("plain-blue", "fillColor"), Some("#DAE8FC"));
        assert_eq!(named_default("plain-blue", "shadow"), None);
        assert_eq!(named_default("blue", "shadow"), Some("1"));
        assert_eq!(named_default("nonsense", "shape"), None);
    }
}
