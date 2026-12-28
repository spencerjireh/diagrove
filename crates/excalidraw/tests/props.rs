//! Properties of the Excalidraw import (docs/specs/07-excalidraw.md, "What holds"):
//! no input makes it fail other than with an error, the same input gives the same
//! output, every element is accounted for, the three forms agree and the output
//! reads back. Every scene is generated here.

mod common;

use std::collections::{HashMap, HashSet};

use common::*;
use diagrove_excalidraw::{import, is_scene, Imported};
use diagrove_model::ElementKind;
use proptest::prelude::*;
use serde_json::{json, Map, Value};

const IDS: [&str; 14] = [
    "a",
    "b",
    "c",
    "d",
    "e",
    "f",
    "g",
    "h",
    "i",
    "j",
    "k",
    "",
    "two words",
    "\u{e9}\u{6f22}",
];
const TYPES: [&str; 15] = [
    "rectangle",
    "ellipse",
    "diamond",
    "stickynote",
    "text",
    "line",
    "arrow",
    "freedraw",
    "image",
    "frame",
    "magicframe",
    "embeddable",
    "iframe",
    "selection",
    "",
];

fn id() -> impl Strategy<Value = Value> {
    prop_oneof![
        12 => proptest::sample::select(&IDS[..]).prop_map(|s| json!(s)),
        1 => Just(Value::Null),
        1 => Just(json!(5)),
    ]
}

fn number() -> impl Strategy<Value = Value> {
    prop_oneof![
        8 => (-4000i32..4000).prop_map(|n| json!(f64::from(n) / 8.0)),
        2 => (-300.0f64..300.0).prop_map(|n| json!(n)),
        1 => Just(json!(1e10)),
        1 => Just(json!(-1e9)),
        1 => Just(json!("12")),
        1 => Just(Value::Null),
    ]
}

fn colour() -> impl Strategy<Value = Value> {
    proptest::sample::select(vec![
        json!("#1e1e1e"),
        json!("#F00"),
        json!("#ff000080"),
        json!("#abcd"),
        json!("transparent"),
        json!("red"),
        json!(""),
        json!(7),
        Value::Null,
    ])
}

fn word(values: &'static [&'static str]) -> impl Strategy<Value = Value> {
    prop_oneof![
        6 => proptest::sample::select(values).prop_map(|s| json!(s)),
        1 => Just(json!("other")),
        1 => Just(json!(3)),
        1 => Just(Value::Null),
    ]
}

fn point() -> impl Strategy<Value = Value> {
    prop_oneof![
        10 => ((-200i32..200), (-200i32..200)).prop_map(|(x, y)| json!([x, f64::from(y) / 4.0])),
        1 => Just(json!([1])),
        1 => Just(json!("p")),
        1 => Just(json!([1, 2, 3])),
        1 => Just(json!([1e12, 0])),
    ]
}

fn text() -> impl Strategy<Value = Value> {
    prop_oneof![
        4 => "[a-z <>&\"\n\r\t]{0,12}".prop_map(|s| json!(s)),
        1 => Just(json!("caf\u{e9}\u{0}\u{1f600}")),
        1 => Just(json!(1)),
    ]
}

/// One member of an element: its name and a value, sometimes of the wrong type.
fn member() -> impl Strategy<Value = (&'static str, Value)> {
    let binding = || {
        prop_oneof![
            5 => id().prop_map(|i| json!({"elementId": i, "focus": 0, "gap": 1})),
            1 => Just(Value::Null),
            1 => Just(json!("a")),
        ]
    };
    prop_oneof![
        proptest::sample::select(&["x", "y", "width", "height"][..])
            .prop_flat_map(|k| number().prop_map(move |v| (k, v))),
        proptest::sample::select(&["x", "y", "width", "height"][..])
            .prop_flat_map(|k| number().prop_map(move |v| (k, v))),
        proptest::sample::select(
            &[
                "angle",
                "strokeWidth",
                "roughness",
                "opacity",
                "fontSize",
                "fontFamily",
                "seed"
            ][..]
        )
        .prop_flat_map(|k| number().prop_map(move |v| (k, v))),
        proptest::sample::select(&["strokeColor", "backgroundColor"][..])
            .prop_flat_map(|k| colour().prop_map(move |v| (k, v))),
        word(&["hachure", "cross-hatch", "zigzag", "solid"]).prop_map(|v| ("fillStyle", v)),
        word(&["solid", "dashed", "dotted"]).prop_map(|v| ("strokeStyle", v)),
        word(&["left", "center", "right"]).prop_map(|v| ("textAlign", v)),
        word(&["top", "middle", "bottom"]).prop_map(|v| ("verticalAlign", v)),
        word(&["round", "sharp"]).prop_map(|v| ("strokeSharpness", v)),
        word(&[
            "arrow",
            "bar",
            "dot",
            "triangle",
            "diamond_outline",
            "crowfoot_many"
        ])
        .prop_map(|v| ("startArrowhead", v)),
        word(&[
            "arrow",
            "bar",
            "dot",
            "triangle",
            "diamond_outline",
            "crowfoot_many"
        ])
        .prop_map(|v| ("endArrowhead", v)),
        prop_oneof![
            Just(json!({"type": 3})),
            Just(json!({"type": 2})),
            Just(json!({"type": 3, "value": 8})),
            Just(Value::Null),
            Just(json!(1)),
        ]
        .prop_map(|v| ("roundness", v)),
        proptest::collection::vec(proptest::sample::select(&["g1", "g2", "g3"][..]), 0..3)
            .prop_map(|v| ("groupIds", json!(v))),
        proptest::collection::vec(proptest::sample::select(&["g1", "g2", "g3"][..]), 1..3)
            .prop_map(|v| ("groupIds", json!(v))),
        id().prop_map(|v| ("frameId", v)),
        id().prop_map(|v| ("containerId", v)),
        id().prop_map(|v| ("containerId", v)),
        binding().prop_map(|v| ("startBinding", v)),
        binding().prop_map(|v| ("endBinding", v)),
        proptest::collection::vec(point(), 0..6).prop_map(|v| ("points", json!(v))),
        proptest::collection::vec(point(), 1..6).prop_map(|v| ("points", json!(v))),
        proptest::collection::vec(point(), 1..6).prop_map(|v| ("points", json!(v))),
        text().prop_map(|v| ("text", v)),
        text().prop_map(|v| ("originalText", v)),
        any::<bool>().prop_map(|v| ("autoResize", json!(v))),
        any::<bool>().prop_map(|v| ("elbowed", json!(v))),
        proptest::sample::select(&["f1", "f2", "f3", "none"][..])
            .prop_map(|v| ("fileId", json!(v))),
        proptest::sample::select(&["f1", "f2", "f3", "none"][..])
            .prop_map(|v| ("fileId", json!(v))),
        Just(("crop", json!({"x": 1}))),
        Just(("arc", json!({}))),
        Just(("scale", json!([-1, 1]))),
        prop_oneof![
            Just(json!("https://example.com/?a=1&b=2")),
            Just(json!("relative")),
            Just(json!(4)),
        ]
        .prop_map(|v| ("link", v)),
        text().prop_map(|v| ("name", v)),
    ]
}

/// The id of one of the first elements of a scene.
fn near() -> impl Strategy<Value = Value> {
    proptest::sample::select(&IDS[..5]).prop_map(|s| json!(s))
}

/// What an element of each type usually carries, so that the generated scenes have
/// labels, bindings, frames and groups and not only loose members.
fn usual() -> impl Strategy<Value = Vec<(&'static str, Value)>> {
    (
        proptest::collection::vec(point(), 1..6),
        (near(), near(), near(), near()),
        proptest::sample::select(&["f1", "f2", "f3", "none"][..]),
        proptest::sample::select(&["g1", "g2"][..]),
        proptest::collection::vec(0u8..10, 7),
    )
        .prop_map(
            |(points, (container, frame, start, end), file, group, dice)| {
                let mut out = Vec::new();
                if dice[0] < 9 {
                    out.push(("points", json!(points)));
                }
                if dice[1] < 6 {
                    out.push(("containerId", container));
                }
                if dice[2] < 3 {
                    out.push(("frameId", frame));
                }
                if dice[3] < 6 {
                    out.push(("startBinding", json!({"elementId": start})));
                    out.push(("endBinding", json!({"elementId": end})));
                }
                if dice[4] < 9 {
                    out.push(("fileId", json!(file)));
                }
                if dice[5] < 4 {
                    out.push(("groupIds", json!(["inner", group])));
                }
                if dice[6] < 3 {
                    out.push(("backgroundColor", json!("#ffc9c9")));
                }
                out
            },
        )
}

/// An element without its id: the scene gives the ids, mostly one each.
fn element() -> impl Strategy<Value = Value> {
    let object = (
        prop_oneof![
            14 => proptest::sample::select(&TYPES[..13]).prop_map(|s| json!(s)),
            1 => proptest::sample::select(&TYPES[13..]).prop_map(|s| json!(s)),
            1 => Just(Value::Null),
        ],
        prop_oneof![12 => Just(false), 1 => Just(true)],
        usual(),
        proptest::collection::vec(member(), 0..8),
    )
        .prop_map(|(kind, deleted, usual, members)| {
            let mut map = Map::new();
            if !kind.is_null() {
                map.insert("type".to_owned(), kind);
            }
            if deleted {
                map.insert("isDeleted".to_owned(), json!(true));
            }
            for (name, value) in usual.into_iter().chain(members) {
                map.insert(name.to_owned(), value);
            }
            Value::Object(map)
        });
    prop_oneof![
        40 => object,
        1 => Just(json!(3)),
        1 => Just(Value::Null),
    ]
}

fn scene() -> impl Strategy<Value = Value> {
    (
        proptest::collection::vec(
            (
                element(),
                prop_oneof![9 => Just(None), 1 => id().prop_map(Some)],
            ),
            0..14,
        ),
        proptest::sample::select(vec![
            json!("#ffffff"),
            json!("#FDA"),
            json!("transparent"),
            json!("blue"),
            Value::Null,
        ]),
    )
        .prop_map(|(elements, background)| {
            let elements: Vec<Value> = elements
                .into_iter()
                .enumerate()
                .map(|(n, (mut element, other))| {
                    if let Value::Object(map) = &mut element {
                        // Its own id, or now and then another one, a repeated one or none.
                        match other.unwrap_or_else(|| json!(IDS[n % IDS.len()])) {
                            Value::Null => {}
                            id => {
                                map.insert("id".to_owned(), id);
                            }
                        }
                    }
                    element
                })
                .collect();
            json!({
                "type": "excalidraw",
                "version": 2,
                "elements": elements,
                "appState": {"viewBackgroundColor": background},
                "files": {
                    "f1": {"dataURL": "data:image/png;base64,iVBORw0KGgo="},
                    "f2": {"dataURL": "data:image/svg+xml;base64,PHN2Zy8+"},
                    "f3": {"dataURL": "data:text/plain;base64,QQ=="},
                },
            })
        })
}

/// The elements that are not dropped: their place and, when they have one, their id.
fn kept(scene: &Value) -> Vec<(usize, Option<&str>)> {
    scene["elements"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(n, e)| match e.get("id").and_then(Value::as_str) {
            None => Some((n, None)),
            Some(_) if e.get("isDeleted") == Some(&json!(true)) => None,
            Some(id) => Some((n, Some(id))),
        })
        .collect()
}

fn check(scene: &Value, r: &Imported) -> Result<(), TestCaseError> {
    let page = &r.document.pages[0];
    prop_assert_eq!(r.document.pages.len(), 1);
    prop_assert!(page.validate().is_empty(), "{:?}", page.validate());
    let all = page.elements();
    prop_assert_eq!(all[0].id.as_str(), "0");
    prop_assert_eq!(all[1].id.as_str(), "1");
    let cells = &all[2..];

    // IDs in the order written; parents first.
    let mut seen: HashSet<&str> = HashSet::from(["1"]);
    for (n, c) in cells.iter().enumerate() {
        prop_assert_eq!(&c.id, &format!("x{}", n + 1));
        prop_assert!(
            seen.contains(c.parent.as_deref().unwrap()),
            "parent after child: {}",
            c.id
        );
        seen.insert(&c.id);
    }

    // Each element that is not dropped: one cell, one label or one `left out` line.
    let kept = kept(scene);
    let from_elements: Vec<&str> = cells.iter().filter_map(excalidraw_id).collect();
    let unique: HashSet<&str> = from_elements.iter().copied().collect();
    prop_assert_eq!(
        unique.len(),
        from_elements.len(),
        "an element gave two cells"
    );
    let left_out = r
        .notes
        .iter()
        .filter(|n| n.starts_with("left out "))
        .count();
    let labels = cells
        .iter()
        .filter(|c| !c.style.has_token("text") && c.style.get("fontFamily").is_some())
        .count();
    prop_assert_eq!(kept.len(), from_elements.len() + left_out + labels);
    let ids: HashSet<&str> = kept.iter().filter_map(|(_, id)| *id).collect();
    for id in &from_elements {
        prop_assert!(ids.contains(id), "a cell from no element: {id:?}");
    }

    // Notes: one line each, in scene order.
    let mut places: HashMap<String, Vec<usize>> = HashMap::new();
    for (n, id) in &kept {
        let key = match id {
            None => format!("element {}", n + 1),
            Some(id) => (*id).to_owned(),
        };
        places.entry(key).or_default().push(*n);
    }
    let mut at = 0;
    for note in &r.notes {
        prop_assert!(!note.contains(['\n', '\r']), "{note:?}");
        let rest = note
            .strip_prefix("left out ")
            .or_else(|| note.strip_prefix("approximated "));
        prop_assert!(rest.is_some(), "{note:?}");
        let rest = rest.unwrap();
        // The id ends at the last `: ` that leaves a known id before it.
        let place = rest
            .match_indices(": ")
            .filter_map(|(i, _)| places.get(&rest[..i]))
            .flat_map(|p| p.iter().copied())
            .filter(|p| *p >= at)
            .min();
        prop_assert!(place.is_some(), "out of order or of no element: {note:?}");
        at = place.unwrap();
    }

    for c in cells {
        let style = c.style.to_string();
        let g = c.geometry.as_ref().unwrap();
        let mut numbers = vec![g.x, g.y, g.width, g.height];
        for p in g
            .source_point
            .iter()
            .chain(&g.target_point)
            .chain(&g.points)
        {
            numbers.extend([p.x, p.y]);
        }
        for v in numbers {
            prop_assert!(v.is_finite());
            prop_assert!(((v * 100.0).round() / 100.0 - v).abs() < 1e-9, "{v}");
            prop_assert!(!(v == 0.0 && v.is_sign_negative()));
        }
        prop_assert!(g.width >= 0.0 && g.height >= 0.0);
        if excalidraw_id(c).is_none() {
            // A group cell: two members or more, around all of them.
            prop_assert_eq!(style.as_str(), "group");
            prop_assert!(!c.connectable);
            let members: Vec<_> = page.children(&c.id).collect();
            prop_assert!(members.len() >= 2);
            for m in members {
                prop_assert!(excalidraw_id(m).is_some());
                let mg = m.geometry.as_ref().unwrap();
                let xs: Vec<f64> = if m.kind == ElementKind::Edge {
                    mg.source_point
                        .iter()
                        .chain(&mg.target_point)
                        .chain(&mg.points)
                        .map(|p| p.x)
                        .collect()
                } else {
                    vec![mg.x, mg.x + mg.width]
                };
                for x in xs {
                    prop_assert!(x >= -0.011 && x <= g.width + 0.011, "{x} in {}", g.width);
                }
            }
            continue;
        }
        prop_assert_eq!(c.style.get("html"), Some("1"));
        prop_assert!(!style.contains("NaN") && !style.contains("inf") && !style.contains("e+"));
        if c.kind == ElementKind::Edge {
            prop_assert!(g.source_point.is_some() && g.target_point.is_some());
            prop_assert!(c.style.get("rotation").is_none());
            for end in [&c.source, &c.target].into_iter().flatten() {
                let other = page.get(end).unwrap();
                prop_assert_eq!(other.kind, ElementKind::Shape);
                prop_assert!(excalidraw_id(other).is_some());
            }
        } else {
            prop_assert!(c.source.is_none() && c.target.is_none());
        }
    }

    // The file reads back as the same cells and is written again unchanged.
    let xml = drawio(r);
    let back = diagrove_compat_drawio::import_str(&xml);
    prop_assert!(back.is_ok(), "{:?}", back.err());
    let back = back.unwrap();
    prop_assert!(back.warnings.is_empty(), "{:?}", back.warnings);
    let again = &back.document.pages[0];
    prop_assert_eq!(again.elements().len(), all.len());
    for (a, b) in again.elements().iter().zip(all) {
        prop_assert_eq!(&a.id, &b.id);
        prop_assert_eq!(&a.parent, &b.parent);
        prop_assert_eq!(a.kind, b.kind);
        prop_assert_eq!(&a.label, &b.label);
        prop_assert_eq!(a.style.to_string(), b.style.to_string());
        prop_assert_eq!(&a.geometry, &b.geometry);
        prop_assert_eq!(&a.source, &b.source);
        prop_assert_eq!(&a.target, &b.target);
        prop_assert_eq!(&a.metadata, &b.metadata);
    }
    prop_assert_eq!(&again.settings.background, &page.settings.background);
    let rewritten = drawio(&Imported {
        document: back.document,
        notes: Vec::new(),
    });
    prop_assert_eq!(rewritten, xml);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 600, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn any_bytes_end_in_a_result(bytes in proptest::collection::vec(any::<u8>(), 0..400)) {
        let _ = import(&bytes);
        let _ = is_scene(&bytes);
        let mut as_png = SIGNATURE.to_vec();
        as_png.extend_from_slice(&bytes);
        let _ = import(&as_png);
        let _ = is_scene(&as_png);
    }

    #[test]
    fn any_text_ends_in_a_result(text in "[\\[\\]{}\":,0-9a-z\\\\ eE.+-]{0,200}") {
        let _ = import(text.as_bytes());
        let _ = is_scene(text.as_bytes());
        let in_svg = format!("<!-- payload-type:application/vnd.excalidraw+json --><!-- payload-start -->{text}<!-- payload-end -->");
        let _ = import(in_svg.as_bytes());
        let _ = import(&png(&text));
        let wrapped = json!({"encoding": "bstring", "compressed": true, "encoded": text}).to_string();
        let _ = import(svg(&wrapped, None).as_bytes());
    }

    #[test]
    fn any_chunk_text_ends_in_a_result(text in proptest::collection::vec(any::<u8>(), 0..300)) {
        let mut file = SIGNATURE.to_vec();
        file.extend(text_chunk(KEYWORD, &text));
        let _ = import(&file);
    }

    #[test]
    fn a_damaged_file_ends_in_a_result(
        scene in scene(),
        form in 0..3,
        cut in any::<proptest::sample::Index>(),
        flips in proptest::collection::vec((any::<proptest::sample::Index>(), any::<u8>()), 0..4),
    ) {
        let text = scene.to_string();
        let env = envelope(text.as_bytes(), true);
        let mut file = match form {
            0 => text.into_bytes(),
            1 => png(&env),
            _ => svg(&env, Some("2")).into_bytes(),
        };
        for (at, byte) in flips {
            let at = at.index(file.len());
            file[at] = byte;
        }
        let _ = import(&file);
        let _ = is_scene(&file);
        let _ = import(&file[..cut.index(file.len())]);
    }

    #[test]
    fn a_scene_gives_one_result_for_every_element(scene in scene()) {
        let text = scene.to_string();
        let r = import(text.as_bytes());
        prop_assert!(r.is_ok(), "{:?}", r.err());
        let r = r.unwrap();
        prop_assert!(is_scene(text.as_bytes()));
        // The same input, the same output.
        let second = import(text.as_bytes()).unwrap();
        prop_assert_eq!(&second, &r);
        prop_assert_eq!(drawio(&second), drawio(&r));
        check(&scene, &r)?;
    }

    #[test]
    fn the_three_forms_agree(scene in scene(), compressed in any::<bool>()) {
        let text = scene.to_string();
        let r = import(text.as_bytes()).unwrap();
        let env = envelope(text.as_bytes(), compressed);
        let from_png = import(&png(&env));
        prop_assert_eq!(from_png.as_ref(), Ok(&r));
        for version in [None, Some("1"), Some("2")] {
            let file = svg(&env, version);
            prop_assert!(is_scene(file.as_bytes()));
            let from_svg = import(file.as_bytes());
            prop_assert_eq!(from_svg.as_ref(), Ok(&r));
        }
    }
}

/// The generator reaches every kind of result the properties above speak of.
#[test]
fn generated_scenes_cover_the_rules() {
    use proptest::strategy::ValueTree;
    use proptest::test_runner::{Config, TestRunner};
    let mut runner = TestRunner::new_with_rng(
        Config::default(),
        proptest::test_runner::TestRng::deterministic_rng(
            proptest::test_runner::RngAlgorithm::ChaCha,
        ),
    );
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for _ in 0..400 {
        let scene = scene().new_tree(&mut runner).unwrap().current();
        let r = import(scene.to_string().as_bytes()).unwrap();
        let page = &r.document.pages[0];
        for c in &page.elements()[2..] {
            let mut count = |what: &'static str, yes: bool| {
                if yes {
                    *seen.entry(what).or_default() += 1;
                }
            };
            let from_element = excalidraw_id(c).is_some();
            count("group", !from_element);
            count("shape", from_element && c.kind == ElementKind::Shape);
            count("edge", c.kind == ElementKind::Edge);
            count(
                "label",
                !c.style.has_token("text") && c.style.get("fontFamily").is_some(),
            );
            count("text", c.style.has_token("text"));
            count("image", c.style.get("image").is_some());
            count("frame", c.style.get("container").is_some());
            count("bound end", c.source.is_some() || c.target.is_some());
            count(
                "in a frame",
                page.get(c.parent.as_deref().unwrap())
                    .is_some_and(|p| p.style.get("container").is_some()),
            );
            count(
                "waypoints",
                c.geometry.as_ref().is_some_and(|g| !g.points.is_empty()),
            );
            count("rotation", c.style.get("rotation").is_some());
        }
        for note in &r.notes {
            for reason in [
                "no id",
                "duplicate id",
                "unknown element type",
                "no points",
                "image data missing",
                "ellipse arc drawn as a whole ellipse",
                "embed drawn as a box with its link",
                "image crop is not kept",
                "fill of a line is not kept",
                "colour not understood",
            ] {
                if note.contains(reason) {
                    *seen.entry(reason).or_default() += 1;
                }
            }
        }
    }
    for what in [
        "group",
        "shape",
        "edge",
        "label",
        "text",
        "image",
        "frame",
        "bound end",
        "in a frame",
        "waypoints",
        "rotation",
        "no id",
        "duplicate id",
        "unknown element type",
        "no points",
        "image data missing",
        "ellipse arc drawn as a whole ellipse",
        "embed drawn as a box with its link",
        "image crop is not kept",
        "fill of a line is not kept",
        "colour not understood",
    ] {
        assert!(
            seen.get(what).copied().unwrap_or(0) >= 3,
            "{what}: {seen:?}"
        );
    }
}
