//! Properties of the Excalidraw export (docs/specs/07-excalidraw.md, export, "What
//! holds"): any page gives a scene, the same page the same scene; ids are unique and
//! every reference resolves; the import accepts the scene; every cell is accounted
//! for; importing a scene and exporting it gives the scene back over the members the
//! contract lists; and export, import, export is stable. Every page and scene is
//! generated here.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use diagrove_excalidraw::{export, import};
use diagrove_geom::Point;
use diagrove_model::{Element, ElementKind, Geometry, Page};
use diagrove_style::Style;
use proptest::prelude::*;
use serde_json::{json, Map, Value};

// ---------------------------------------------------------------------------------
// Pages
// ---------------------------------------------------------------------------------

const STYLE_PARTS: [&str; 62] = [
    "group",
    "text",
    "text",
    "ellipse",
    "rhombus",
    "image",
    "swimlane",
    "cloud",
    "shape=image",
    "shape=cloud",
    "shape=ellipse",
    "container=1",
    "container=1",
    "rotation=30",
    "rotation=-90",
    "rotation=270.25",
    "html=1",
    "html=1",
    "whiteSpace=wrap",
    "rounded=1",
    "sketch=1",
    "jiggle=2",
    "dashed=1",
    "dashPattern=1 3",
    "dashPattern=8 8",
    "strokeColor=#f00",
    "strokeColor=none",
    "strokeColor=bad",
    "fillColor=#00FF00",
    "fillColor=none",
    "fillColor=default",
    "fontColor=#123456",
    "fontColor=x",
    "fillStyle=zigzag",
    "fillStyle=hachure",
    "fillStyle=solid",
    "strokeWidth=3",
    "strokeWidth=0.5",
    "opacity=50",
    "opacity=0",
    "fontSize=20",
    "fontSize=7.5",
    "fontFamily=Virgil",
    "fontFamily=Arial",
    "align=left",
    "verticalAlign=bottom",
    "image=data:image/png,AAAA",
    "image=data:image/png,AAAA",
    "image=http://x.test/a.png",
    "startArrow=oval",
    "startArrow=none",
    "endArrow=none",
    "endArrow=none",
    "endArrow=open",
    "endArrow=weird",
    "startFill=0",
    "endFill=0",
    "curved=1",
    "edgeStyle=orthogonalEdgeStyle",
    "flipH=1",
    "flipV=1",
    "",
];

const LABELS: [&str; 10] = [
    "",
    "",
    "a",
    "two\nlines",
    "<b>bold</b>",
    "a<br>b",
    "x &amp; y",
    "  spaced  ",
    "\u{e9}\u{6f22}\u{1f600}",
    "<div>p</div>",
];

/// What a generated cell is made of. Ids are `c<n>`; parents and terminals are
/// picked by number among the cells, the layers and a cell that does not exist.
#[derive(Clone, Debug)]
struct Cell {
    parent: usize,
    kind: u8,
    visible: bool,
    style: Vec<&'static str>,
    label: &'static str,
    geometry: Option<[f64; 4]>,
    ends: [Option<[f64; 2]>; 2],
    waypoints: Vec<[f64; 2]>,
    terminals: [Option<usize>; 2],
    excalidraw_id: Option<&'static str>,
    seed: Option<&'static str>,
    link: Option<&'static str>,
}

fn coordinate() -> impl Strategy<Value = f64> {
    prop_oneof![
        6 => (-800i32..800).prop_map(|n| f64::from(n) / 4.0),
        2 => -300.0f64..300.0,
    ]
}

fn pair() -> impl Strategy<Value = [f64; 2]> {
    (coordinate(), coordinate()).prop_map(|(x, y)| [x, y])
}

fn cell(count: usize) -> impl Strategy<Value = Cell> {
    let reference = move || 0..count + 4;
    (
        (
            reference(),
            prop_oneof![6 => Just(0u8), 4 => Just(1u8), 1 => Just(2u8)],
            prop_oneof![12 => Just(true), 1 => Just(false)],
            proptest::collection::vec(proptest::sample::select(&STYLE_PARTS[..]), 0..5),
            proptest::sample::select(&LABELS[..]),
            proptest::option::weighted(
                0.9,
                (pair(), pair()).prop_map(|(a, b)| [a[0], a[1], b[0], b[1]]),
            ),
        ),
        (
            proptest::option::weighted(0.7, pair()),
            proptest::option::weighted(0.7, pair()),
            proptest::collection::vec(pair(), 0..3),
            proptest::option::weighted(0.5, reference()),
            proptest::option::weighted(0.5, reference()),
            proptest::option::weighted(
                0.3,
                proptest::sample::select(&["same", "other", "", "same-label", "c1"][..]),
            ),
            proptest::option::weighted(
                0.3,
                proptest::sample::select(&["7", "0", "9007199254740992", "-3", "x"][..]),
            ),
            proptest::option::weighted(
                0.2,
                proptest::sample::select(&["https://example.com/a", "mailto:a@x.test", "page"][..]),
            ),
        ),
    )
        .prop_map(
            |(
                (parent, kind, visible, style, label, geometry),
                (source_point, target_point, waypoints, source, target, excalidraw_id, seed, link),
            )| Cell {
                parent,
                kind,
                visible,
                style,
                label,
                geometry,
                ends: [source_point, target_point],
                waypoints,
                terminals: [source, target],
                excalidraw_id,
                seed,
                link,
            },
        )
}

fn cells() -> impl Strategy<Value = Vec<Cell>> {
    (0usize..14).prop_flat_map(|count| proptest::collection::vec(cell(count), count))
}

/// The id a reference number stands for: mostly a layer or a cell, sometimes the
/// root or nothing.
fn name(reference: usize, count: usize) -> String {
    match reference {
        r if r < count => format!("c{r}"),
        r if r == count => "1".to_owned(),
        r if r == count + 1 => "2".to_owned(),
        r if r == count + 2 => "missing".to_owned(),
        _ => "1".to_owned(),
    }
}

fn blank(id: &str, parent: Option<&str>, kind: ElementKind) -> Element {
    Element {
        id: id.to_owned(),
        parent: parent.map(str::to_owned),
        kind,
        label: String::new(),
        style: Style::default(),
        geometry: None,
        source: None,
        target: None,
        visible: true,
        connectable: true,
        collapsed: false,
        metadata: Vec::new(),
        passthrough: Vec::new(),
    }
}

fn page(cells: &[Cell]) -> Page {
    let mut page = Page::new("p".to_owned(), "Page-1".to_owned());
    page.root = Some("0".to_owned());
    page.push(blank("0", None, ElementKind::Structural));
    page.push(blank("1", Some("0"), ElementKind::Structural));
    page.push(blank("2", Some("0"), ElementKind::Structural));
    let count = cells.len();
    for (n, cell) in cells.iter().enumerate() {
        let kind = match cell.kind {
            0 => ElementKind::Shape,
            1 => ElementKind::Edge,
            _ => ElementKind::Structural,
        };
        let point = |p: [f64; 2]| Point::new(p[0], p[1]);
        let geometry = if kind == ElementKind::Edge {
            cell.geometry.is_some().then(|| Geometry {
                relative: true,
                source_point: cell.ends[0].map(point),
                target_point: cell.ends[1].map(point),
                points: cell.waypoints.iter().copied().map(point).collect(),
                ..Geometry::default()
            })
        } else {
            cell.geometry.map(|g| Geometry {
                x: g[0],
                y: g[1],
                width: g[2],
                height: g[3],
                ..Geometry::default()
            })
        };
        let mut metadata = Vec::new();
        for (key, value) in [
            ("excalidrawId", cell.excalidraw_id),
            ("excalidrawSeed", cell.seed),
            ("link", cell.link),
        ] {
            if let Some(value) = value {
                metadata.push((key.to_owned(), value.to_owned()));
            }
        }
        page.push(Element {
            label: cell.label.to_owned(),
            style: Style::parse(&cell.style.join(";")),
            geometry,
            source: cell.terminals[0].map(|r| name(r, count)),
            target: cell.terminals[1].map(|r| name(r, count)),
            visible: cell.visible,
            metadata,
            ..blank(&format!("c{n}"), Some(&name(cell.parent, count)), kind)
        });
    }
    page
}

fn elements(scene: &Value) -> &Vec<Value> {
    scene["elements"].as_array().unwrap()
}

fn by_id(scene: &Value) -> BTreeMap<String, &Value> {
    elements(scene)
        .iter()
        .map(|e| (e["id"].as_str().unwrap().to_owned(), e))
        .collect()
}

/// Ids are unique and every reference names an element or a file of the scene.
fn check_references(scene: &Value) -> Result<(), TestCaseError> {
    let all = elements(scene);
    let ids: HashMap<&str, &Value> = all.iter().map(|e| (e["id"].as_str().unwrap(), e)).collect();
    prop_assert_eq!(ids.len(), all.len(), "ids are not unique");
    let files = scene["files"].as_object().unwrap();
    let mut images = 0;
    for e in all {
        let id = e["id"].as_str().unwrap();
        if let Some(frame) = e["frameId"].as_str() {
            prop_assert_eq!(&ids[frame]["type"], "frame");
        }
        if let Some(container) = e["containerId"].as_str() {
            let bound = ids[container]["boundElements"].as_array().unwrap();
            let entry = json!({"id": id, "type": "text"});
            prop_assert!(bound.contains(&entry));
        }
        for bound in e["boundElements"].as_array().unwrap() {
            let other = ids[bound["id"].as_str().unwrap()];
            if bound["type"] == "text" {
                prop_assert_eq!(&other["type"], "text");
                prop_assert_eq!(&other["containerId"], id);
            } else {
                prop_assert_eq!(&other["type"], "arrow");
                prop_assert!(
                    other["startBinding"]["elementId"] == id
                        || other["endBinding"]["elementId"] == id
                );
            }
        }
        for binding in ["startBinding", "endBinding"] {
            if let Some(target) = e.get(binding).and_then(|b| b["elementId"].as_str()) {
                prop_assert_eq!(&e["type"], "arrow");
                prop_assert_ne!(&ids[target]["type"], "frame");
                let bound = ids[target]["boundElements"].as_array().unwrap();
                let entry = json!({"id": id, "type": "arrow"});
                prop_assert_eq!(bound.iter().filter(|b| **b == entry).count(), 1);
            }
        }
        if e["type"] == "image" {
            images += 1;
            prop_assert_eq!(&e["fileId"], id);
            prop_assert_eq!(&files[id]["id"], id);
        }
        if e["type"] == "arrow" || e["type"] == "line" {
            prop_assert_eq!(&e["points"][0], &json!([0, 0]));
        }
    }
    prop_assert_eq!(files.len(), images);
    Ok(())
}

/// Every cell that is not the root, a layer or dropped gives one element, a group id
/// only, or a `left out` line. Counted over the elements that are not texts, since
/// a text shape and the text of a line look alike.
fn check_accounting(page: &Page, scene: &Value, notes: &[String]) -> Result<(), TestCaseError> {
    let left_out: HashSet<&str> = notes
        .iter()
        .filter_map(|n| n.strip_prefix("left out "))
        .map(|n| n.split(':').next().unwrap())
        .collect();
    let mut expected = 0;
    let mut expected_left_out = 0;
    // (cell, whether its parent is a layer, whether its parent is an edge)
    let mut open: Vec<(&Element, bool, bool)> = Vec::new();
    for layer in page.layers() {
        if layer.visible {
            open.extend(page.children(&layer.id).map(|c| (c, true, false)));
        }
    }
    while let Some((cell, on_layer, on_edge)) = open.pop() {
        if !cell.visible || cell.kind == ElementKind::Structural {
            continue;
        }
        let style = &cell.style;
        if cell.kind == ElementKind::Edge {
            if left_out.contains(cell.id.as_str()) {
                expected_left_out += 1;
            } else {
                expected += 1;
            }
        } else if on_edge {
            prop_assert!(left_out.contains(cell.id.as_str()), "{}", cell.id);
            expected_left_out += 1;
            continue;
        } else if !style.has_token("group") {
            let frame =
                style.get("container") == Some("1") && on_layer && style.get("rotation").is_none();
            if frame || !style.has_token("text") {
                prop_assert!(!left_out.contains(cell.id.as_str()), "{}", cell.id);
                expected += 1;
            } else if left_out.contains(cell.id.as_str()) {
                expected_left_out += 1;
            }
        } else {
            prop_assert!(!left_out.contains(cell.id.as_str()), "{}", cell.id);
        }
        open.extend(
            page.children(&cell.id)
                .map(|c| (c, false, cell.kind == ElementKind::Edge)),
        );
    }
    let others = elements(scene)
        .iter()
        .filter(|e| e["type"] != "text")
        .count();
    prop_assert_eq!(others, expected);
    prop_assert_eq!(left_out.len(), expected_left_out);
    Ok(())
}

/// The outermost group of each element, for groups that the import keeps: those
/// with two members or more, a bound text going with its container.
fn outer_groups(scene: &Value) -> BTreeSet<BTreeSet<String>> {
    let mut members: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut cells: BTreeMap<String, usize> = BTreeMap::new();
    for e in elements(scene) {
        if let Some(group) = e["groupIds"].as_array().unwrap().last() {
            let group = group.as_str().unwrap().to_owned();
            members
                .entry(group.clone())
                .or_default()
                .insert(e["id"].as_str().unwrap().to_owned());
            if e["type"] != "text" || e["containerId"].is_null() {
                *cells.entry(group).or_default() += 1;
            }
        }
    }
    members
        .into_iter()
        .filter(|(group, _)| cells.get(group).copied().unwrap_or(0) >= 2)
        .map(|(_, ids)| ids)
        .collect()
}

/// An element without the members that export, import, export does not keep as
/// they are: the ids of groups, the order of bound elements, and the fill style of
/// a shape without a fill (the import writes none, and its sketch key then gives
/// `hachure`), and how the text of an arrow is aligned (the import keeps no
/// alignment on an arrow).
///
/// With `loose_path` the element is an edge or the text of one on a page with a
/// drawn shape, and where it lies is left out: an edge attached to a drawn shape
/// ends on the box of the cell in the first export and on the larger box of the
/// picture in the second (07, fourth round, "The element").
fn settled(element: &Value, on_arrow: bool, loose_path: bool) -> Value {
    let mut e = element.as_object().unwrap().clone();
    e.remove("groupIds");
    if loose_path {
        for member in ["x", "y", "width", "height", "points"] {
            e.remove(member);
        }
    }
    if on_arrow {
        e.remove("textAlign");
        e.remove("verticalAlign");
    }
    if e["backgroundColor"] == "transparent" {
        e.remove("fillStyle");
    }
    let mut bound: Vec<String> = e["boundElements"]
        .as_array()
        .unwrap()
        .iter()
        .map(Value::to_string)
        .collect();
    bound.sort();
    e.insert("boundElements".to_owned(), json!(bound));
    Value::Object(e)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 1500, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn any_page_gives_a_scene_that_holds_together(cells in cells()) {
        let page = page(&cells);
        let exported = export(&page);
        prop_assert_eq!(&exported, &export(&page));
        let scene: Value = serde_json::from_str(&exported.scene).unwrap();
        prop_assert_eq!(&scene["type"], "excalidraw");
        prop_assert_eq!(&scene["version"], 2);
        prop_assert_eq!(&scene["source"], "diagrove");
        check_references(&scene)?;
        check_accounting(&page, &scene, &exported.notes)?;

        // The notes: one line each, in document order of their cells.
        let mut last = 0;
        for note in &exported.notes {
            prop_assert!(!note.contains('\n'));
            let rest = note
                .strip_prefix("left out ")
                .or_else(|| note.strip_prefix("approximated "));
            prop_assert!(rest.is_some(), "{}", note);
            let id = rest.unwrap().split(':').next().unwrap();
            let place = page.position(id);
            prop_assert!(place.is_some(), "{}", note);
            prop_assert!(place.unwrap() >= last, "{:?}", exported.notes);
            last = place.unwrap();
        }

        // The import accepts the scene and has nothing to say about it.
        let back = import(exported.scene.as_bytes());
        prop_assert!(back.is_ok(), "{:?}", back.err());
        let back = back.unwrap();
        prop_assert_eq!(&back.notes, &Vec::<String>::new());

        // Export, import, export.
        let again = export(&back.document.pages[0]);
        prop_assert_eq!(&again.notes, &Vec::<String>::new());
        let again: Value = serde_json::from_str(&again.scene).unwrap();
        check_references(&again)?;
        let first = by_id(&scene);
        let second = by_id(&again);
        prop_assert_eq!(
            first.keys().collect::<Vec<_>>(),
            second.keys().collect::<Vec<_>>()
        );
        let drawn = exported.notes.iter().any(|n| n.ends_with(" drawn as an image"));
        let is_edge = |e: &Value| e["type"] == "arrow" || e["type"] == "line";
        let edge_texts: BTreeSet<String> = first
            .iter()
            .filter(|(_, e)| is_edge(e))
            .map(|(id, _)| format!("{id}-label"))
            .collect();
        for (id, element) in &first {
            let on_arrow = element["containerId"]
                .as_str()
                .is_some_and(|c| first[c]["type"] == "arrow");
            let of_edge = is_edge(element)
                || (element["type"] == "text"
                    && edge_texts.iter().any(|t| id.starts_with(t.as_str())));
            let loose = drawn && of_edge;
            prop_assert_eq!(
                settled(element, on_arrow, loose),
                settled(second[id], on_arrow, loose),
                "{}",
                id
            );
        }
        // A drawn shape comes back as an image with the same file.
        for (id, element) in &first {
            if element["type"] == "image" {
                prop_assert_eq!(&second[id]["type"], "image");
                prop_assert_eq!(&scene["files"][id.as_str()], &again["files"][id.as_str()]);
            }
        }
        prop_assert_eq!(&scene["files"], &again["files"]);
        prop_assert_eq!(&scene["appState"], &again["appState"]);
        prop_assert_eq!(outer_groups(&scene), outer_groups(&again));

        // A third export is the second one, byte for byte apart from nothing.
        let third = import(serde_json::to_string(&again).unwrap().as_bytes()).unwrap();
        let third: Value = serde_json::from_str(&export(&third.document.pages[0]).scene).unwrap();
        prop_assert_eq!(&third, &again);
    }
}

// ---------------------------------------------------------------------------------
// Scenes
// ---------------------------------------------------------------------------------

const COLOURS: [&str; 5] = ["#1e1e1e", "#e03131", "#ffec99", "#000000", "transparent"];
const HEADS: [&str; 16] = [
    "arrow",
    "bar",
    "circle",
    "dot",
    "circle_outline",
    "triangle",
    "triangle_outline",
    "diamond",
    "diamond_outline",
    "crowfoot_one",
    "cardinality_many",
    "crowfoot_one_or_many",
    "cardinality_exactly_one",
    "cardinality_zero_or_one",
    "cardinality_zero_or_many",
    "something_new",
];
const TEXTS: [&str; 7] = [
    "a",
    "Two\nlines",
    "a < b & c > d",
    "&amp; <b>not bold</b>",
    "  spaces  ",
    "\u{e9}\u{6f22}\u{1f600} \"q\"",
    "gap\n\nbelow",
];

/// What the import and then the export make of an arrowhead (the two tables).
fn head_after(head: &Value) -> Value {
    match head.as_str() {
        None => Value::Null,
        Some("bar") => json!("bar"),
        Some("circle" | "dot") => json!("circle"),
        Some("cardinality_many") => json!("crowfoot_many"),
        Some(
            h @ ("circle_outline"
            | "triangle"
            | "triangle_outline"
            | "diamond"
            | "diamond_outline"
            | "crowfoot_one"
            | "crowfoot_one_or_many"
            | "cardinality_exactly_one"
            | "cardinality_zero_or_one"
            | "cardinality_zero_or_many"),
        ) => json!(h),
        Some(_) => json!("arrow"),
    }
}

/// The choices one generated element is made from.
#[derive(Clone, Debug)]
struct Draft {
    kind: u8,
    at: [f64; 4],
    angle: f64,
    colours: [usize; 2],
    numbers: [u32; 4],
    words: [usize; 4],
    points: Vec<[f64; 2]>,
    heads: [usize; 2],
    text: Option<usize>,
    seed: Option<u64>,
    link: bool,
    frame: usize,
    group: usize,
    bind: [usize; 2],
}

fn draft() -> impl Strategy<Value = Draft> {
    (
        (
            0u8..8,
            (coordinate(), coordinate(), 0.0f64..300.0, 0.0f64..300.0),
            prop_oneof![3 => Just(0.0), 2 => 0.0f64..6.2],
            (0usize..5, 0usize..5),
            (1u32..5, 0u32..3, 0u32..101, 8u32..40),
            (0usize..4, 0usize..3, 0usize..9, 0usize..3),
        ),
        (
            proptest::collection::vec(pair(), 1..4),
            (0usize..17, 0usize..17),
            proptest::option::weighted(0.5, 0usize..7),
            proptest::option::weighted(0.7, 0u64..(1 << 53) + 1),
            any::<bool>(),
            0usize..4,
            0usize..5,
            (0usize..12, 0usize..12),
        ),
    )
        .prop_map(
            |(
                (kind, at, angle, colours, numbers, words),
                (points, heads, text, seed, link, frame, group, bind),
            )| Draft {
                kind,
                at: [at.0, at.1, at.2, at.3],
                angle,
                colours: [colours.0, colours.1],
                numbers: [numbers.0, numbers.1, numbers.2, numbers.3],
                words: [words.0, words.1, words.2, words.3],
                points,
                heads: [heads.0, heads.1],
                text,
                seed,
                link,
                frame,
                group,
                bind: [bind.0, bind.1],
            },
        )
}

/// A scene of rectangles, ellipses, diamonds, texts, lines, arrows, images and
/// frames, with flat groups, within what the round trip speaks of: a text is bound
/// to a shape or an arrow, an arrow has a head and a line has none, an edge is not
/// turned, the members of a group share a frame, and a link is one the import
/// keeps.
fn scene(drafts: &[Draft]) -> Value {
    const KINDS: [&str; 8] = [
        "rectangle",
        "ellipse",
        "diamond",
        "text",
        "line",
        "arrow",
        "image",
        "frame",
    ];
    const FILLS: [&str; 4] = ["hachure", "cross-hatch", "zigzag", "solid"];
    const STROKES: [&str; 3] = ["solid", "dashed", "dotted"];
    const FONTS: [u32; 9] = [1, 2, 3, 5, 6, 7, 8, 9, 10];
    let kind = |d: &Draft| KINDS[usize::from(d.kind)];
    let frames: Vec<usize> = (0..drafts.len())
        .filter(|&n| kind(&drafts[n]) == "frame")
        .collect();
    // The frame of each group is that of its first member.
    let mut group_frame: HashMap<usize, Value> = HashMap::new();
    let mut elements = Vec::new();
    let mut files = Map::new();
    for (n, d) in drafts.iter().enumerate() {
        let id = format!("e{n}");
        let kind = kind(d);
        let mut e = Map::new();
        e.insert("id".into(), json!(id));
        e.insert("type".into(), json!(kind));
        e.insert("x".into(), json!(d.at[0]));
        e.insert("y".into(), json!(d.at[1]));
        e.insert("width".into(), json!(d.at[2]));
        e.insert("height".into(), json!(d.at[3]));
        e.insert("strokeColor".into(), json!(COLOURS[d.colours[0]]));
        // A line with a fill would lose it, with a note.
        let background = if kind == "line" {
            "transparent"
        } else {
            COLOURS[d.colours[1]]
        };
        e.insert("backgroundColor".into(), json!(background));
        e.insert("fillStyle".into(), json!(FILLS[d.words[0]]));
        e.insert("strokeWidth".into(), json!(d.numbers[0]));
        e.insert("strokeStyle".into(), json!(STROKES[d.words[1]]));
        e.insert("roughness".into(), json!(d.numbers[1]));
        e.insert("opacity".into(), json!(d.numbers[2]));
        e.insert(
            "roundness".into(),
            if d.words[3] == 0 {
                Value::Null
            } else {
                json!({"type": 2})
            },
        );
        if let Some(seed) = d.seed {
            e.insert("seed".into(), json!(seed));
        }
        e.insert(
            "link".into(),
            if d.link {
                json!(format!("https://example.com/{n}"))
            } else {
                Value::Null
            },
        );
        if kind != "frame" {
            let frame = match frames.get(d.frame) {
                Some(&f) => json!(format!("e{f}")),
                None => Value::Null,
            };
            let frame = if d.group > 0 {
                group_frame.entry(d.group).or_insert(frame).clone()
            } else {
                frame
            };
            e.insert("frameId".into(), frame);
            e.insert(
                "groupIds".into(),
                if d.group > 0 {
                    json!([format!("g{}", d.group)])
                } else {
                    json!([])
                },
            );
        }
        let is_edge = kind == "line" || kind == "arrow";
        e.insert(
            "angle".into(),
            json!(if is_edge || kind == "frame" {
                0.0
            } else {
                d.angle
            }),
        );
        match kind {
            "line" | "arrow" => {
                let mut points = vec![json!([0, 0])];
                points.extend(d.points.iter().map(|p| json!(p)));
                e.insert("points".into(), json!(points));
                if kind == "arrow" {
                    let head = |h: usize| HEADS.get(h).map_or(Value::Null, |h| json!(h));
                    let (start, mut end) = (head(d.heads[0]), head(d.heads[1]));
                    if start.is_null() && end.is_null() {
                        end = json!("arrow");
                    }
                    e.insert("startArrowhead".into(), start);
                    e.insert("endArrowhead".into(), end);
                    for (member, target) in [("startBinding", d.bind[0]), ("endBinding", d.bind[1])]
                    {
                        if target < drafts.len() && target != n {
                            e.insert(
                                member.into(),
                                json!({"elementId": format!("e{target}"), "focus": 0, "gap": 1}),
                            );
                        }
                    }
                } else {
                    e.insert("startArrowhead".into(), Value::Null);
                    e.insert("endArrowhead".into(), Value::Null);
                }
            }
            "text" => {
                let text = TEXTS[d.text.unwrap_or(0)];
                e.insert("text".into(), json!(text));
                e.insert("originalText".into(), json!(text));
                e.insert("fontSize".into(), json!(d.numbers[3]));
                e.insert("fontFamily".into(), json!(FONTS[d.words[2]]));
                e.insert("containerId".into(), Value::Null);
                e.insert("autoResize".into(), json!(d.link));
            }
            "image" => {
                e.insert("fileId".into(), json!(format!("f{n}")));
                files.insert(
                    format!("f{n}"),
                    json!({"id": format!("f{n}"), "mimeType": "image/png", "dataURL": "data:image/png;base64,iVBORw0KGgo=", "created": 1}),
                );
            }
            "frame" => {
                e.insert(
                    "name".into(),
                    d.text.map_or(Value::Null, |t| json!(TEXTS[t])),
                );
            }
            _ => {}
        }
        let holds_text = matches!(kind, "rectangle" | "ellipse" | "diamond" | "arrow");
        let bound = d.text.filter(|_| holds_text).map(|t| {
            let mut text = Map::new();
            text.insert("id".into(), json!(format!("t{n}")));
            text.insert("type".into(), json!("text"));
            text.insert("containerId".into(), json!(id));
            text.insert("text".into(), json!(TEXTS[t]));
            text.insert("originalText".into(), json!(TEXTS[t]));
            text.insert("strokeColor".into(), json!(COLOURS[d.colours[1]]));
            text.insert("fontSize".into(), json!(d.numbers[3]));
            text.insert("fontFamily".into(), json!(FONTS[d.words[2]]));
            text.insert("frameId".into(), e["frameId"].clone());
            text.insert("groupIds".into(), e["groupIds"].clone());
            Value::Object(text)
        });
        elements.push(Value::Object(e));
        elements.extend(bound);
    }
    json!({"type": "excalidraw", "version": 2, "elements": elements, "files": files})
}

/// How far a coordinate may be off after the round trip (export ruling 16: the
/// import rounds a frame, a group in it and a member of the group each on its own,
/// and the export rounds their sum once more).
const WITHIN: f64 = 0.03;

fn close(a: &Value, b: &Value, within: f64) -> bool {
    (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() <= within
}

/// The outermost groups as sets of ids, for groups of two members or more; the
/// `rename` gives the id an element of the scene has after the round trip.
fn partition(scene: &Value, rename: &dyn Fn(&Value) -> String) -> BTreeSet<BTreeSet<String>> {
    let mut members: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut cells: BTreeMap<String, usize> = BTreeMap::new();
    for e in elements(scene) {
        if e["type"] == "frame" {
            continue;
        }
        if let Some(group) = e["groupIds"].as_array().and_then(|g| g.last()) {
            let group = group.as_str().unwrap().to_owned();
            members.entry(group.clone()).or_default().insert(rename(e));
            if e["type"] != "text" || e["containerId"].is_null() {
                *cells.entry(group).or_default() += 1;
            }
        }
    }
    members
        .into_iter()
        .filter(|(group, _)| cells.get(group).copied().unwrap_or(0) >= 2)
        .map(|(_, ids)| ids)
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 1000, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn importing_and_exporting_a_scene_gives_it_back(drafts in proptest::collection::vec(draft(), 0..12)) {
        let source = scene(&drafts);
        let imported = import(source.to_string().as_bytes()).unwrap();
        prop_assert_eq!(&imported.notes, &Vec::<String>::new());
        let exported = export(&imported.document.pages[0]);
        prop_assert_eq!(&exported.notes, &Vec::<String>::new());
        let back: Value = serde_json::from_str(&exported.scene).unwrap();
        check_references(&back)?;
        let after = by_id(&back);
        let attached = |e: &Value, member: &str| {
            e.get(member)
                .and_then(|b| b["elementId"].as_str())
                .is_some_and(|target| {
                    let target = elements(&source).iter().find(|o| o["id"] == target).unwrap();
                    // A bound text is not a shape, and a frame takes no edge back.
                    target["type"] != "frame"
                        && target["type"] != "line"
                        && target["type"] != "arrow"
                        && !(target["type"] == "text" && !target["containerId"].is_null())
                })
        };
        // The id an element comes back under: a bound text is named after its
        // container.
        let rename = |e: &Value| match e["containerId"].as_str() {
            Some(container) if e["type"] == "text" => format!("{container}-label"),
            _ => e["id"].as_str().unwrap().to_owned(),
        };
        let mut expected = 0;
        for e in elements(&source) {
            expected += 1;
            let id = rename(e);
            let kind = e["type"].as_str().unwrap();
            let bound_text = kind == "text" && !e["containerId"].is_null();
            let got = after.get(&id);
            prop_assert!(got.is_some(), "no element for {}", id);
            let got = *got.unwrap();
            prop_assert_eq!(&got["type"], &e["type"], "{}", id);
            let is_edge = kind == "line" || kind == "arrow";
            let is_shape = matches!(kind, "rectangle" | "ellipse" | "diamond");

            if !bound_text {
                if let Some(seed) = e.get("seed") {
                    prop_assert_eq!(&got["seed"], seed, "{}", id);
                }
                prop_assert_eq!(&got["link"], &e["link"], "{}", id);
                if kind != "frame" {
                    prop_assert_eq!(&got["opacity"], &e["opacity"], "{}", id);
                    prop_assert!(close(&got["angle"], &e["angle"], 0.0002), "{}", id);
                }
            }
            if is_shape || is_edge || kind == "text" {
                prop_assert_eq!(&got["strokeColor"], &e["strokeColor"], "{}", id);
            }
            if is_shape || is_edge {
                for member in ["strokeWidth", "strokeStyle", "roughness"] {
                    prop_assert_eq!(&got[member], &e[member], "{} {}", id, member);
                }
            }
            if is_shape {
                prop_assert_eq!(&got["backgroundColor"], &e["backgroundColor"], "{}", id);
                if e["backgroundColor"] != "transparent" {
                    prop_assert_eq!(&got["fillStyle"], &e["fillStyle"], "{}", id);
                }
            }
            if kind == "text" {
                for member in ["text", "fontSize", "fontFamily"] {
                    prop_assert_eq!(&got[member], &e[member], "{} {}", id, member);
                }
                prop_assert_eq!(&got["containerId"], &e["containerId"], "{}", id);
            }
            if kind == "frame" {
                prop_assert_eq!(&got["name"], &e["name"], "{}", id);
            } else {
                prop_assert_eq!(&got["frameId"], &e["frameId"], "{}", id);
            }
            if is_edge {
                prop_assert_eq!(&got["startArrowhead"], &head_after(&e["startArrowhead"]), "{}", id);
                prop_assert_eq!(&got["endArrowhead"], &head_after(&e["endArrowhead"]), "{}", id);
                let absolute = |e: &Value, which: usize| {
                    let points = e["points"].as_array().unwrap();
                    let p = if which == 0 { &points[0] } else { points.last().unwrap() };
                    [
                        e["x"].as_f64().unwrap() + p[0].as_f64().unwrap(),
                        e["y"].as_f64().unwrap() + p[1].as_f64().unwrap(),
                    ]
                };
                let ends = [attached(e, "startBinding"), attached(e, "endBinding")];
                for (which, end_attached) in ends.into_iter().enumerate() {
                    let binding = &got[["startBinding", "endBinding"][which]];
                    prop_assert_eq!(!binding.is_null(), end_attached, "{}", id);
                    if !end_attached {
                        let (a, b) = (absolute(got, which), absolute(e, which));
                        prop_assert!((a[0] - b[0]).abs() <= WITHIN && (a[1] - b[1]).abs() <= WITHIN, "{} {:?} {:?}", id, a, b);
                    }
                }
                prop_assert_eq!(
                    got["points"].as_array().unwrap().len(),
                    e["points"].as_array().unwrap().len()
                );
            } else if !bound_text {
                for member in ["x", "y", "width", "height"] {
                    prop_assert!(close(&got[member], &e[member], WITHIN), "{} {}", id, member);
                }
            }
        }
        prop_assert_eq!(after.len(), expected);
        prop_assert_eq!(partition(&source, &rename), partition(&back, &|e| e["id"].as_str().unwrap().to_owned()));
    }
}
