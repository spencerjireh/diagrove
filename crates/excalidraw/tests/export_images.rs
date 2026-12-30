//! Shapes without an Excalidraw element as pictures (docs/specs/07-excalidraw.md,
//! "Contract (M6, fourth round): shapes as images"). Every page here is written for
//! this project.

use base64::Engine;
use serde_json::Value;

const BOX: [f64; 4] = [10.0, 20.0, 100.0, 40.0];

fn page(cells: &str) -> diagrove_model::Document {
    let xml = format!(
        r#"<mxfile><diagram id="p" name="Page-1"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>{cells}</root></mxGraphModel></diagram></mxfile>"#
    );
    diagrove_compat_drawio::import_str(&xml)
        .unwrap_or_else(|e| panic!("{e:?}: {xml}"))
        .document
}

/// The scene and the notes of a page with these cells; the export is the same
/// twice, and the import reads it.
fn export(cells: &str) -> (Value, Vec<String>) {
    let document = page(cells);
    let exported = diagrove_excalidraw::export(&document.pages[0]);
    assert_eq!(exported, diagrove_excalidraw::export(&document.pages[0]));
    diagrove_excalidraw::import(exported.scene.as_bytes()).unwrap_or_else(|e| panic!("{e}"));
    (
        serde_json::from_str(&exported.scene).unwrap(),
        exported.notes,
    )
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn shape_in(id: &str, parent: &str, label: &str, style: &str, at: [f64; 4]) -> String {
    format!(
        r#"<mxCell id="{id}" value="{}" style="{}" vertex="1" parent="{parent}"><mxGeometry x="{}" y="{}" width="{}" height="{}" as="geometry"/></mxCell>"#,
        xml(label),
        xml(style),
        at[0],
        at[1],
        at[2],
        at[3]
    )
}

fn shape(id: &str, label: &str, style: &str, at: [f64; 4]) -> String {
    shape_in(id, "1", label, style, at)
}

fn element<'a>(scene: &'a Value, id: &str) -> &'a Value {
    scene["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == id)
        .unwrap_or_else(|| panic!("no element {id}"))
}

fn has(scene: &Value, id: &str) -> bool {
    scene["elements"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["id"] == id)
}

/// The picture of the image element `id`, decoded.
fn picture(scene: &Value, id: &str) -> String {
    let file = &scene["files"][id];
    assert_eq!(file["id"], id);
    assert_eq!(file["mimeType"], "image/svg+xml");
    assert_eq!(file["created"], 1);
    let url = file["dataURL"].as_str().unwrap();
    let data = url
        .strip_prefix("data:image/svg+xml;base64,")
        .unwrap_or_else(|| panic!("{url}"));
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .unwrap();
    String::from_utf8(bytes).unwrap()
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or_else(|| panic!("{value}"))
}

/// `x`, `y`, `width`, `height` of an element.
fn bounds(e: &Value) -> [f64; 4] {
    ["x", "y", "width", "height"].map(|m| number(&e[m]))
}

/// Checks a picture against "The picture" for an element of this size.
#[track_caller]
fn assert_stands_alone(svg: &str, width: f64, height: f64) {
    let doc = roxmltree::Document::parse(svg).unwrap_or_else(|e| panic!("{e}: {svg}"));
    let root = doc.root_element();
    assert_eq!(root.tag_name().name(), "svg");
    assert_eq!(
        root.tag_name().namespace(),
        Some("http://www.w3.org/2000/svg")
    );
    let plain = |name: &str| -> f64 {
        let text = root.attribute(name).unwrap();
        assert!(
            text.bytes().all(|b| b.is_ascii_digit() || b == b'.'),
            "{name}={text}"
        );
        text.parse().unwrap()
    };
    assert!((plain("width") - width).abs() <= 0.01);
    assert!((plain("height") - height).abs() <= 0.01);
    let view: Vec<f64> = root
        .attribute("viewBox")
        .unwrap()
        .split_whitespace()
        .map(|n| n.parse().unwrap())
        .collect();
    assert_eq!(view.len(), 4);
    assert!((view[2] - width).abs() <= 0.01 && (view[3] - height).abs() <= 0.01);

    let ids: Vec<&str> = doc
        .descendants()
        .filter_map(|n| n.attribute("id"))
        .collect();
    let mut draws = false;
    for node in doc.descendants().filter(roxmltree::Node::is_element) {
        let name = node.tag_name().name();
        assert!(!matches!(name, "script" | "foreignObject"), "{name}");
        draws |= matches!(
            name,
            "path"
                | "rect"
                | "ellipse"
                | "circle"
                | "line"
                | "polyline"
                | "polygon"
                | "text"
                | "image"
        );
        for attribute in node.attributes() {
            let (key, value) = (attribute.name(), attribute.value());
            assert!(!key.starts_with("on"), "{key}");
            if key == "href" {
                let inside = value.strip_prefix('#').is_some_and(|id| ids.contains(&id));
                assert!(inside || value.starts_with("data:"), "{value}");
            }
            let mut rest = value;
            while let Some(at) = rest.find("url(") {
                rest = &rest[at + 4..];
                let target = rest.split(')').next().unwrap().trim_matches(['"', '\'']);
                let inside = target.strip_prefix('#').is_some_and(|id| ids.contains(&id));
                assert!(inside || target.starts_with("data:"), "{value}");
            }
        }
    }
    assert!(draws, "{svg}");
    assert!(!svg.contains("<!DOCTYPE"));
}

/// The element's box holds the cell's box, each side within 0.01 or outside it.
#[track_caller]
fn assert_holds(e: &Value, cell: [f64; 4]) {
    let [x, y, w, h] = bounds(e);
    assert!(x <= cell[0] + 0.01 && y <= cell[1] + 0.01, "{e}");
    assert!(x + w >= cell[0] + cell[2] - 0.01, "{e}");
    assert!(y + h >= cell[1] + cell[3] - 0.01, "{e}");
    assert!(w - cell[2] <= 4096.0 && h - cell[3] <= 4096.0, "{e}");
}

#[test]
fn a_drawn_shape_is_an_image_with_a_picture_of_it() {
    for (style, name) in [
        ("swimlane;fillColor=#dae8fc", "swimlane"),
        ("shape=cylinder3;size=10", "cylinder3"),
        ("shape=hexagon;gradientColor=#7ea6e0", "hexagon"),
        ("triangle", "triangle"),
        ("shape=umlActor", "umlActor"),
        ("shape=step;sketch=1;fillColor=#e1d5e7", "step"),
        ("shape=nothing.of.the.kind", "nothing.of.the.kind"),
    ] {
        let (scene, notes) = export(&shape("a", "", style, BOX));
        assert_eq!(
            notes,
            [format!("approximated a: shape {name} drawn as an image")]
        );
        let e = element(&scene, "a");
        assert_eq!(e["type"], "image", "{style}");
        assert_eq!(e["fileId"], "a");
        assert_eq!(e["status"], "saved");
        assert_eq!(e["scale"], serde_json::json!([1, 1]));
        assert_eq!(e["crop"], Value::Null);
        assert_eq!(e["roundness"], Value::Null);
        assert_eq!(e["strokeColor"], "transparent");
        assert_eq!(e["backgroundColor"], "transparent");
        assert_eq!(e["fillStyle"], "solid");
        assert_eq!(e["strokeWidth"], 1);
        assert_eq!(e["strokeStyle"], "solid");
        assert_eq!(e["roughness"], 0);
        assert_eq!(e["angle"], 0);
        assert_eq!(e["boundElements"], serde_json::json!([]));
        assert_holds(e, BOX);
        let [_, _, w, h] = bounds(e);
        assert_stands_alone(&picture(&scene, "a"), w, h);
        assert_eq!(scene["files"].as_object().unwrap().len(), 1);
    }
}

#[test]
fn a_box_off_the_whole_numbers_is_still_held() {
    let cell = [10.37, -20.62, 33.33, 17.49];
    let (scene, _) = export(&shape("a", "", "shape=hexagon;strokeWidth=4", cell));
    let e = element(&scene, "a");
    assert_holds(e, cell);
    let [_, _, w, h] = bounds(e);
    assert_stands_alone(&picture(&scene, "a"), w, h);
}

#[test]
fn a_size_that_is_not_above_zero_stays_a_rectangle() {
    for at in [
        [10.0, 20.0, 0.0, 40.0],
        [10.0, 20.0, 100.0, 0.0],
        [10.0, 20.0, 0.004, 40.0],
        [10.0, 20.0, -100.0, 40.0],
        [10.0, 20.0, 100.0, -40.0],
    ] {
        let (scene, notes) = export(&shape(
            "a",
            "<b>t</b>",
            "shape=hexagon;html=1;strokeColor=nope",
            at,
        ));
        assert_eq!(
            notes,
            [
                "approximated a: shape hexagon drawn as a rectangle",
                "approximated a: label formatting is not kept",
                "approximated a: colour not understood",
            ],
            "{at:?}"
        );
        assert_eq!(element(&scene, "a")["type"], "rectangle");
        assert_eq!(element(&scene, "a-label")["containerId"], "a");
        assert_eq!(scene["files"], serde_json::json!({}));
    }
}

#[test]
fn the_label_is_in_the_picture_and_nowhere_else() {
    let plain = export(&shape("a", "", "shape=hexagon;html=1", BOX)).0;
    let (scene, notes) = export(&shape(
        "a",
        "<b>Hi</b>",
        "shape=hexagon;html=1;strokeColor=nope;fontColor=nope",
        BOX,
    ));
    // Neither `label formatting is not kept` nor `colour not understood`.
    assert_eq!(notes, ["approximated a: shape hexagon drawn as an image"]);
    assert_eq!(scene["elements"].as_array().unwrap().len(), 1);
    assert_eq!(element(&scene, "a")["boundElements"], serde_json::json!([]));
    assert!(picture(&scene, "a").len() > picture(&plain, "a").len());

    // A label the SVG export does not draw is said to be lost.
    let (scene, notes) = export(&shape("a", "Hi", "shape=hexagon;noLabel=1", BOX));
    assert_eq!(
        notes,
        [
            "approximated a: shape hexagon drawn as an image",
            "approximated a: label of an image is not exported",
        ]
    );
    assert_eq!(scene["elements"].as_array().unwrap().len(), 1);
}

#[test]
fn a_label_outside_the_shape_makes_the_box_larger() {
    let style = "shape=umlActor;html=1;verticalLabelPosition=bottom;verticalAlign=top";
    let cell = [100.0, 100.0, 30.0, 60.0];
    let (bare, _) = export(&shape("a", "", style, cell));
    let (scene, notes) = export(&shape("a", "A long name", style, cell));
    assert_eq!(notes, ["approximated a: shape umlActor drawn as an image"]);
    let (small, large) = (bounds(element(&bare, "a")), bounds(element(&scene, "a")));
    assert_holds(element(&scene, "a"), cell);
    assert!(large[3] >= small[3] + 10.0, "{small:?} {large:?}");
    assert!(large[2] > small[2], "{small:?} {large:?}");
    assert_stands_alone(&picture(&scene, "a"), large[2], large[3]);
}

#[test]
fn the_turn_is_on_the_element_and_about_the_centre_of_the_cell() {
    let style = "shape=umlActor;html=1;verticalLabelPosition=bottom;verticalAlign=top";
    let cell = [100.0, 100.0, 30.0, 60.0];
    let (scene, _) = export(&shape("a", "Name", &format!("{style};rotation=40"), cell));
    let e = element(&scene, "a");
    assert_eq!(e["angle"], 0.698132);
    assert_holds(e, cell);
    // The box is centred on the cell's box, so the turn about its centre is the
    // cell's turn.
    let [x, y, w, h] = bounds(e);
    assert!((x + w / 2.0 - 115.0).abs() <= 0.01, "{e}");
    assert!((y + h / 2.0 - 130.0).abs() <= 0.01, "{e}");
    assert_stands_alone(&picture(&scene, "a"), w, h);

    // The picture itself is not turned: its drawing is the one without the key.
    let (flat, _) = export(&shape("a", "Name", style, cell));
    let drawing = |svg: &str| svg.split_once('\n').unwrap().1.to_owned();
    assert_eq!(
        drawing(&picture(&scene, "a")),
        drawing(&picture(&flat, "a"))
    );
    assert_eq!(element(&flat, "a")["angle"], 0);
}

#[test]
fn flips_are_drawn_into_the_picture() {
    let (plain, _) = export(&shape("a", "", "triangle", BOX));
    for flip in ["flipH=1", "flipV=1"] {
        let (scene, _) = export(&shape("a", "", &format!("triangle;{flip}"), BOX));
        assert_eq!(element(&scene, "a")["scale"], serde_json::json!([1, 1]));
        assert_ne!(picture(&scene, "a"), picture(&plain, "a"), "{flip}");
    }
}

#[test]
fn shadow_and_opacity_are_not_in_the_picture() {
    let (plain, _) = export(&shape("a", "x", "shape=hexagon", BOX));
    let (scene, _) = export(&shape("a", "x", "shape=hexagon;shadow=1;opacity=40", BOX));
    assert_eq!(picture(&scene, "a"), picture(&plain, "a"));
    assert_eq!(element(&scene, "a")["opacity"], 40);
    assert_eq!(element(&plain, "a")["opacity"], 100);
}

#[test]
fn the_picture_shows_the_cell_alone() {
    let lane = shape("lane", "Lane", "swimlane", [0.0, 0.0, 200.0, 120.0]);
    let (alone, _) = export(&lane);
    let cells = [
        lane,
        shape_in("in", "lane", "inside", "", [20.0, 40.0, 80.0, 40.0]),
        shape("over", "over", "shape=cloud", [10.0, 10.0, 60.0, 40.0]),
    ]
    .concat();
    let (scene, _) = export(&cells);
    assert_eq!(picture(&scene, "lane"), picture(&alone, "lane"));
    assert_eq!(scene["files"].as_object().unwrap().len(), 2);
    // A drawn shape with elements below it is a group, its own id first.
    assert_eq!(
        element(&scene, "lane")["groupIds"],
        serde_json::json!(["lane"])
    );
    assert_eq!(
        element(&scene, "in")["groupIds"],
        serde_json::json!(["lane"])
    );
    assert_eq!(element(&alone, "lane")["groupIds"], serde_json::json!([]));
}

#[test]
fn a_cell_below_another_is_drawn_where_the_scene_puts_it() {
    let cells = [
        shape("g", "", "group", [100.0, 200.0, 300.0, 300.0]),
        shape_in("a", "g", "", "shape=hexagon", BOX),
    ]
    .concat();
    let (scene, _) = export(&cells);
    assert_holds(element(&scene, "a"), [110.0, 220.0, 100.0, 40.0]);
}

#[test]
fn a_cell_that_paints_nothing_still_gives_a_picture() {
    let (scene, notes) = export(&shape(
        "a",
        "",
        "shape=hexagon;fillColor=none;strokeColor=none",
        BOX,
    ));
    assert_eq!(notes, ["approximated a: shape hexagon drawn as an image"]);
    let [_, _, w, h] = bounds(element(&scene, "a"));
    assert_stands_alone(&picture(&scene, "a"), w, h);
}

#[test]
fn an_edge_ends_on_the_box_of_the_cell_and_binds_to_the_image() {
    let cells = [
        shape("a", "", "shape=hexagon", [0.0, 0.0, 100.0, 40.0]),
        shape("b", "", "shape=cylinder3", [300.0, 0.0, 100.0, 40.0]),
        r#"<mxCell id="e" style="endArrow=classic" edge="1" parent="1" source="a" target="b"><mxGeometry relative="1" as="geometry"/></mxCell>"#.to_owned(),
    ]
    .concat();
    let (scene, _) = export(&cells);
    let e = element(&scene, "e");
    // From the right side of the one cell's box to the left side of the other's,
    // though both elements are larger.
    assert_eq!((number(&e["x"]), number(&e["y"])), (100.0, 20.0));
    assert_eq!(e["points"], serde_json::json!([[0, 0], [200, 0]]));
    assert_eq!(e["startBinding"]["elementId"], "a");
    assert_eq!(e["endBinding"]["elementId"], "b");
    for id in ["a", "b"] {
        assert_eq!(element(&scene, id)["type"], "image");
        assert_eq!(
            element(&scene, id)["boundElements"],
            serde_json::json!([{"id": "e", "type": "arrow"}])
        );
    }
    assert!(number(&element(&scene, "a")["width"]) > 100.0);
}

#[test]
fn ids_and_links_and_seeds_are_those_of_any_shape() {
    let cell = r#"<object id="a" label="" excalidrawId="kept" excalidrawSeed="7" link="https://example.com/"><mxCell style="shape=hexagon" vertex="1" parent="1"><mxGeometry x="0" y="0" width="50" height="50" as="geometry"/></mxCell></object>"#;
    let (scene, notes) = export(cell);
    assert_eq!(notes, ["approximated a: shape hexagon drawn as an image"]);
    let e = element(&scene, "kept");
    assert_eq!(e["fileId"], "kept");
    assert_eq!(e["seed"], 7);
    assert_eq!(e["link"], "https://example.com/");
    assert!(scene["files"]["kept"].is_object());
}

#[test]
fn a_picture_over_two_megabytes_is_not_written() {
    // Text is drawn as outlines, so a long label makes a large picture.
    let label = "The quick brown fox jumps over the lazy dog. ".repeat(400);
    let (scene, notes) = export(&shape(
        "a",
        &label,
        "shape=hexagon;whiteSpace=wrap",
        [0.0, 0.0, 400.0, 40.0],
    ));
    assert_eq!(
        notes,
        ["approximated a: shape hexagon drawn as a rectangle"]
    );
    assert_eq!(element(&scene, "a")["type"], "rectangle");
    assert!(has(&scene, "a-label"));
    assert_eq!(scene["files"], serde_json::json!({}));
}

#[test]
fn the_second_export_keeps_the_image_and_its_file() {
    let cells = [
        shape(
            "a",
            "Lane",
            "swimlane;rotation=30",
            [10.5, 20.25, 160.0, 90.0],
        ),
        shape(
            "b",
            "User",
            "shape=umlActor;verticalLabelPosition=bottom;verticalAlign=top",
            [300.0, 20.0, 30.0, 60.0],
        ),
    ]
    .concat();
    let (first, notes) = export(&cells);
    assert_eq!(notes.len(), 2);
    let text = serde_json::to_string(&first).unwrap();
    let imported = diagrove_excalidraw::import(text.as_bytes()).unwrap();
    assert_eq!(imported.notes, Vec::<String>::new());
    let again = diagrove_excalidraw::export(&imported.document.pages[0]);
    // The cells are image shapes by now.
    assert_eq!(again.notes, Vec::<String>::new());
    let second: Value = serde_json::from_str(&again.scene).unwrap();
    assert_eq!(first["files"], second["files"]);
    for id in ["a", "b"] {
        let (one, two) = (element(&first, id), element(&second, id));
        assert_eq!(two["type"], "image");
        assert_eq!(two["fileId"], id);
        for (a, b) in bounds(one).into_iter().zip(bounds(two)) {
            assert!((a - b).abs() <= 0.03, "{one} {two}");
        }
        assert!((number(&one["angle"]) - number(&two["angle"])).abs() <= 0.0002);
        assert_eq!(one["scale"], two["scale"]);
    }
}

#[test]
fn the_fonts_given_are_the_fonts_loaded() {
    let document = page(&shape("a", "Label", "shape=hexagon", BOX));
    let fonts = diagrove_text::Fonts::bundled();
    assert_eq!(
        diagrove_excalidraw::export_with_fonts(&document.pages[0], &fonts),
        diagrove_excalidraw::export(&document.pages[0])
    );
}

#[test]
fn a_label_over_two_megabytes_is_not_drawn_at_all() {
    // Ruling 3 of the fourth round: no layout for such a label, on either path.
    let cell = |bytes: usize| shape("a", &"a".repeat(bytes), "shape=cloud", BOX);
    let started = std::time::Instant::now();
    let (scene, notes) = export(&cell(2_000_001));
    assert_eq!(notes, ["approximated a: shape cloud drawn as a rectangle"]);
    assert_eq!(element(&scene, "a")["type"], "rectangle");
    assert!(has(&scene, "a-label"));
    assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());

    // Under that limit, a label with more to draw than a picture can hold is not
    // laid out either; one that is not drawn does not count.
    let words = "word ".repeat(30_000);
    let (scene, notes) = export(&shape("a", &words, "shape=cloud", BOX));
    assert_eq!(notes, ["approximated a: shape cloud drawn as a rectangle"]);
    assert_eq!(element(&scene, "a")["type"], "rectangle");
    let (scene, notes) = export(&shape("a", &words, "shape=cloud;noLabel=1", BOX));
    assert_eq!(
        notes,
        [
            "approximated a: shape cloud drawn as an image",
            "approximated a: label of an image is not exported",
        ]
    );
    assert_eq!(element(&scene, "a")["type"], "image");
    assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());
}

#[test]
fn any_shape_value_the_first_rules_do_not_take_is_a_drawn_shape() {
    // Ruling 2 of the fourth round.
    for (style, name) in [
        ("shape=rectangle", "rectangle"),
        ("shape=Ellipse", "Ellipse"),
        ("shape=", ""),
        ("shape=;swimlane", ""),
    ] {
        let (scene, notes) = export(&shape("a", "", style, BOX));
        assert_eq!(
            notes,
            [format!("approximated a: shape {name} drawn as an image")],
            "{style}"
        );
        assert_eq!(element(&scene, "a")["type"], "image");
    }
}
