//! The Excalidraw export rule by rule (docs/specs/07-excalidraw.md, "Contract (M6,
//! third round): export"; the shapes of rule 9 are in `export_images.rs`). Every page
//! here is written for this project.

// The angles here are the six-decimal values the export writes, not constants.
#![allow(clippy::approx_constant)]

use serde_json::{json, Value};

/// Exports the first page of a file whose cells, after the root `0` and the layer
/// `1`, are `cells`.
fn export_model(attributes: &str, cells: &str) -> (Value, Vec<String>) {
    let xml = format!(
        r#"<mxfile><diagram id="p" name="Page-1"><mxGraphModel {attributes}><root><mxCell id="0"/><mxCell id="1" parent="0"/>{cells}</root></mxGraphModel></diagram></mxfile>"#
    );
    let document = diagrove_compat_drawio::import_str(&xml)
        .unwrap_or_else(|e| panic!("{e:?}: {xml}"))
        .document;
    let exported = diagrove_excalidraw::export(&document.pages[0]);
    assert_eq!(exported, diagrove_excalidraw::export(&document.pages[0]));
    let scene: Value =
        serde_json::from_str(&exported.scene).unwrap_or_else(|e| panic!("{e}: {}", exported.scene));
    diagrove_excalidraw::import(exported.scene.as_bytes())
        .unwrap_or_else(|e| panic!("{e}: {}", exported.scene));
    (scene, exported.notes)
}

fn export(cells: &str) -> (Value, Vec<String>) {
    export_model("", cells)
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\n', "&#10;")
}

/// A shape under `parent`.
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

/// A shape on the layer.
fn shape(id: &str, label: &str, style: &str, at: [f64; 4]) -> String {
    shape_in(id, "1", label, style, at)
}

/// An edge under `parent`; `ends` are the `source` and `target` attributes as
/// written (`source="a"`), `geometry` is what its `mxGeometry` holds.
fn edge_in(id: &str, parent: &str, label: &str, style: &str, ends: &str, geometry: &str) -> String {
    format!(
        r#"<mxCell id="{id}" value="{}" style="{}" edge="1" parent="{parent}" {ends}><mxGeometry relative="1" as="geometry">{geometry}</mxGeometry></mxCell>"#,
        xml(label),
        xml(style)
    )
}

fn edge(id: &str, label: &str, style: &str, ends: &str, geometry: &str) -> String {
    edge_in(id, "1", label, style, ends, geometry)
}

fn point(x: f64, y: f64, role: &str) -> String {
    format!(r#"<mxPoint x="{x}" y="{y}" as="{role}"/>"#)
}

fn waypoints(points: &[[f64; 2]]) -> String {
    let inner: String = points
        .iter()
        .map(|p| format!(r#"<mxPoint x="{}" y="{}"/>"#, p[0], p[1]))
        .collect();
    format!(r#"<Array as="points">{inner}</Array>"#)
}

/// A cell wrapped in an `object` with these attributes (written as XML).
fn wrapped(id: &str, attributes: &str, style: &str, at: [f64; 4]) -> String {
    format!(
        r#"<object id="{id}" {attributes}><mxCell style="{}" vertex="1" parent="1"><mxGeometry x="{}" y="{}" width="{}" height="{}" as="geometry"/></mxCell></object>"#,
        xml(style),
        at[0],
        at[1],
        at[2],
        at[3]
    )
}

fn elements(scene: &Value) -> &Vec<Value> {
    scene["elements"].as_array().unwrap()
}

#[track_caller]
fn element<'a>(scene: &'a Value, id: &str) -> &'a Value {
    elements(scene)
        .iter()
        .find(|e| e["id"] == id)
        .unwrap_or_else(|| panic!("no element {id} in {scene}"))
}

fn ids(scene: &Value) -> Vec<&str> {
    elements(scene)
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect()
}

const BOX: [f64; 4] = [10.0, 20.0, 100.0, 40.0];

#[test]
fn an_empty_page_gives_the_scene_object() {
    let (scene, notes) = export("");
    assert_eq!(
        scene,
        json!({
            "type": "excalidraw",
            "version": 2,
            "source": "diagrove",
            "elements": [],
            "appState": {"viewBackgroundColor": "#ffffff", "gridSize": null},
            "files": {}
        })
    );
    assert!(notes.is_empty());
}

#[test]
fn the_page_background_is_the_view_background_when_it_is_a_colour() {
    for (given, want) in [
        ("#FFEC99", "#ffec99"),
        ("#abc", "#aabbcc"),
        ("none", "#ffffff"),
        ("default", "#ffffff"),
        ("red", "#ffffff"),
        ("#12345", "#ffffff"),
    ] {
        let (scene, _) = export_model(&format!(r#"background="{given}""#), "");
        assert_eq!(scene["appState"]["viewBackgroundColor"], want, "{given}");
    }
}

#[test]
fn a_plain_rectangle_has_every_member() {
    let (scene, notes) = export(&shape("a", "", "", BOX));
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(
        elements(&scene)[0],
        json!({
            "id": "a",
            "type": "rectangle",
            "x": 10, "y": 20, "width": 100, "height": 40,
            "angle": 0,
            "strokeColor": "#000000",
            "backgroundColor": "#ffffff",
            "fillStyle": "solid",
            "strokeWidth": 1,
            "strokeStyle": "solid",
            "roughness": 0,
            "opacity": 100,
            "roundness": null,
            "seed": 3826002220u32,
            "version": 1,
            "versionNonce": 0,
            "isDeleted": false,
            "updated": 1,
            "locked": false,
            "index": null,
            "link": null,
            "groupIds": [],
            "frameId": null,
            "boundElements": []
        })
    );
}

#[test]
fn the_seed_without_one_kept_is_the_fnv_1a_hash_of_the_id() {
    // Known values of the 32-bit FNV-1a hash.
    for (id, hash) in [("a", 0xe40c292c_u32), ("foobar", 0xbf9cf968)] {
        let (scene, _) = export(&shape(id, "", "", BOX));
        assert_eq!(element(&scene, id)["seed"], hash, "{id}");
    }
    for (attribute, want) in [
        ("0", json!(0)),
        ("12", json!(12)),
        ("007", json!(7)),
        ("9007199254740992", json!(9007199254740992u64)),
        ("9007199254740993", json!(0xe40c292c_u32)),
        ("-5", json!(0xe40c292c_u32)),
        ("1.0", json!(0xe40c292c_u32)),
        ("1e3", json!(0xe40c292c_u32)),
        (" 4", json!(0xe40c292c_u32)),
        ("", json!(0xe40c292c_u32)),
    ] {
        let cell = wrapped(
            "a",
            &format!(r#"label="" excalidrawSeed="{attribute}""#),
            "",
            BOX,
        );
        let (scene, _) = export(&cell);
        assert_eq!(element(&scene, "a")["seed"], want, "{attribute:?}");
    }
}

#[test]
fn the_kind_of_a_shape_follows_the_first_rule_that_fits() {
    let png = "image=data:image/png,AAAA";
    for (style, kind, note) in [
        ("", "rectangle", None),
        ("rounded=1;whiteSpace=wrap;html=1", "rectangle", None),
        ("ellipse", "ellipse", None),
        ("shape=ellipse", "ellipse", None),
        ("rhombus", "diamond", None),
        ("shape=rhombus;perimeter=rhombusPerimeter", "diamond", None),
        ("text;html=1", "text", None),
        ("text;ellipse", "text", None),
        ("ellipse;rhombus", "ellipse", None),
        // The `shape` key wins over the tokens of rules 6 and 7 (fourth round,
        // ruling 12).
        (
            "ellipse;shape=hexagon",
            "image",
            Some("shape hexagon drawn as an image"),
        ),
        (
            "ellipse;shape=cloud;whiteSpace=wrap;html=1",
            "image",
            Some("shape cloud drawn as an image"),
        ),
        (
            "rhombus;shape=step",
            "image",
            Some("shape step drawn as an image"),
        ),
        ("ellipse;shape=ellipse", "ellipse", None),
        ("rhombus;shape=rhombus", "diamond", None),
        ("ellipse;shape=rhombus", "diamond", None),
        ("rhombus;shape=ellipse", "ellipse", None),
        ("text;ellipse;shape=cloud", "text", None),
        (
            "swimlane",
            "image",
            Some("shape swimlane drawn as an image"),
        ),
        ("icon;cloud", "image", Some("shape cloud drawn as an image")),
        (
            "shape=mxgraph.flowchart.document",
            "image",
            Some("shape mxgraph.flowchart.document drawn as an image"),
        ),
        (
            "triangle;shape=step",
            "image",
            Some("shape step drawn as an image"),
        ),
        (
            "shape=rectangle",
            "image",
            Some("shape rectangle drawn as an image"),
        ),
        (
            "shape=a123456789b123456789c123456789d123456789e",
            "image",
            Some("shape a123456789b123456789c123456789d123456789 drawn as an image"),
        ),
        (
            "shape=image;image=https://example.com/a.png",
            "rectangle",
            Some("image is not embedded"),
        ),
        ("image", "rectangle", Some("image is not embedded")),
        (
            "image;image=data:text/plain,AAAA",
            "rectangle",
            Some("image is not embedded"),
        ),
        (
            "image;image=data:image/png,",
            "rectangle",
            Some("image is not embedded"),
        ),
        (
            "image;image=data:image/png,A_B",
            "rectangle",
            Some("image is not embedded"),
        ),
        (
            "image;image=data:image/PNG,AAAA",
            "rectangle",
            Some("image is not embedded"),
        ),
        (&format!("shape=image;{png}"), "image", None),
        (&format!("image;{png}"), "image", None),
        (
            "image;image=data:image/svg+xml,PHN2Zz48L3N2Zz4=",
            "image",
            None,
        ),
        (&format!("text;{png};image"), "text", None),
        (png, "rectangle", None),
        ("container=1;rotation=30", "rectangle", None),
        ("container=1", "frame", None),
        ("swimlane;container=1", "frame", None),
        ("container=1;container=0", "rectangle", None),
    ] {
        // A text shape needs a text; an image with one would get a note for it.
        let label = if kind == "text" { "x" } else { "" };
        let (scene, notes) = export(&shape("a", label, style, BOX));
        assert_eq!(element(&scene, "a")["type"], kind, "{style}");
        let want: Vec<String> = note
            .iter()
            .map(|n| format!("approximated a: {n}"))
            .collect();
        assert_eq!(notes, want, "{style}");
    }
}

#[test]
fn a_container_is_a_frame_only_on_a_layer() {
    let cells = [
        shape("g", "", "", [0.0, 0.0, 300.0, 300.0]),
        shape_in("inner", "g", "", "container=1", BOX),
    ]
    .concat();
    let (scene, _) = export(&cells);
    assert_eq!(element(&scene, "inner")["type"], "rectangle");
}

#[test]
fn a_frame_has_fixed_looks_and_its_text_as_name() {
    let cells = [
        shape(
            "f",
            "<b>Flow</b>",
            "container=1;html=1;strokeColor=#ff0000;fillColor=red;strokeWidth=5;dashed=1;sketch=1;opacity=40;rounded=1",
            [5.0, 6.0, 300.0, 200.0],
        ),
        shape("e", "", "container=1", [400.0, 0.0, 10.0, 10.0]),
    ]
    .concat();
    let (scene, notes) = export(&cells);
    let f = element(&scene, "f");
    assert_eq!(f["type"], "frame");
    assert_eq!(f["name"], "Flow");
    assert_eq!(f["strokeColor"], "#bbbbbb");
    assert_eq!(f["backgroundColor"], "transparent");
    assert_eq!(f["fillStyle"], "solid");
    assert_eq!(f["strokeWidth"], 2);
    assert_eq!(f["strokeStyle"], "solid");
    assert_eq!(f["roughness"], 0);
    assert_eq!(f["opacity"], 100);
    assert_eq!(f["roundness"], Value::Null);
    assert_eq!(f["angle"], 0);
    assert_eq!(f["groupIds"], json!([]));
    assert_eq!(f["frameId"], Value::Null);
    assert_eq!(element(&scene, "e")["name"], Value::Null);
    assert_eq!(ids(&scene), ["f", "e"]);
    assert_eq!(notes, ["approximated f: label formatting is not kept"]);
}

#[test]
fn geometry_is_absolute_and_never_negative() {
    let cells = [
        shape("g", "", "", [100.0, 200.0, 300.0, 300.0]),
        shape_in("h", "g", "", "", [10.0, 20.0, 200.0, 200.0]),
        shape_in("a", "h", "", "", [1.5, 2.25, -30.0, -40.0]),
        r#"<mxCell id="bare" vertex="1" parent="h"/>"#.to_owned(),
    ]
    .concat();
    let (scene, _) = export(&cells);
    let a = element(&scene, "a");
    assert_eq!(
        [&a["x"], &a["y"], &a["width"], &a["height"]],
        [&json!(81.5), &json!(182.25), &json!(30), &json!(40)]
    );
    let bare = element(&scene, "bare");
    assert_eq!(
        [&bare["x"], &bare["y"], &bare["width"], &bare["height"]],
        [&json!(110), &json!(220), &json!(0), &json!(0)]
    );
}

#[test]
fn numbers_have_two_decimals_and_angles_six() {
    let (scene, _) = export(&shape(
        "a",
        "",
        "rotation=30;strokeWidth=1.005;opacity=33.335",
        [0.125, -0.125, 10.004, 1e-9],
    ));
    let a = element(&scene, "a");
    assert_eq!(a["x"], 0.13);
    assert_eq!(a["y"], -0.13);
    assert_eq!(a["width"], 10);
    assert_eq!(a["height"], 0);
    assert_eq!(a["angle"], 0.523599);
    assert_eq!(a["opacity"], 33.34);
    let text = diagrove_excalidraw::export(
        &diagrove_compat_drawio::import_str(&format!(
            r#"<mxfile><diagram id="p" name="P"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>{}</root></mxGraphModel></diagram></mxfile>"#,
            shape("a", "", "", [-0.001, 123456789012.0, 1e21, 0.000001])
        ))
        .unwrap()
        .document
        .pages[0],
    )
    .scene;
    assert!(
        text.contains(r#""x":0,"y":123456789012,"width":1000000000000000000000,"height":0,"#),
        "{text}"
    );
    assert!(!text.contains("e+") && !text.contains("-0,"), "{text}");
}

#[test]
fn the_angle_is_the_rotation_brought_into_a_turn() {
    for (rotation, angle) in [
        ("0", 0.0),
        ("90", 1.570796),
        ("-90", 4.712389),
        ("360", 0.0),
        ("450", 1.570796),
        ("359.99999", 6.283185),
        ("abc", 0.0),
        ("", 0.0),
    ] {
        let (scene, _) = export(&shape("a", "", &format!("rotation={rotation}"), BOX));
        assert_eq!(element(&scene, "a")["angle"], angle, "{rotation}");
    }
}

#[test]
fn colours_follow_the_colour_rules() {
    for (given, stroke, bad) in [
        ("none", "transparent", false),
        ("#F00", "#ff0000", false),
        ("#12ABcd", "#12abcd", false),
        ("default", "#000000", false),
        ("red", "#000000", true),
        ("#1234", "#000000", true),
        ("#11223344", "#000000", true),
        ("transparent", "#000000", true),
        ("", "#000000", true),
        ("light-dark(#000,#fff)", "#000000", true),
    ] {
        let (scene, notes) = export(&shape("a", "", &format!("strokeColor={given}"), BOX));
        assert_eq!(element(&scene, "a")["strokeColor"], stroke, "{given}");
        assert_eq!(!notes.is_empty(), bad, "{given}");
    }
    let (scene, notes) = export(&shape(
        "a",
        "x",
        "strokeColor=red;fillColor=blue;fontColor=green",
        BOX,
    ));
    assert_eq!(element(&scene, "a")["backgroundColor"], "#ffffff");
    assert_eq!(element(&scene, "a-label")["strokeColor"], "#000000");
    assert_eq!(notes, ["approximated a: colour not understood"]);
    // A font colour that no text uses is not judged.
    let (_, notes) = export(&shape("a", "", "fontColor=green", BOX));
    assert!(notes.is_empty());
    let (scene, _) = export(&shape("a", "", "fillColor=none", BOX));
    assert_eq!(element(&scene, "a")["backgroundColor"], "transparent");
}

#[test]
fn stroke_fill_and_sketch_keys_give_their_members() {
    for (style, member, want) in [
        ("fillStyle=hachure", "fillStyle", json!("hachure")),
        ("fillStyle=cross-hatch", "fillStyle", json!("cross-hatch")),
        ("fillStyle=zigzag", "fillStyle", json!("zigzag")),
        ("sketch=1;fillStyle=solid", "fillStyle", json!("solid")),
        ("fillStyle=dots", "fillStyle", json!("solid")),
        ("sketch=1;fillStyle=dots", "fillStyle", json!("hachure")),
        ("sketch=1", "fillStyle", json!("hachure")),
        ("sketch=0", "fillStyle", json!("solid")),
        ("strokeWidth=3.5", "strokeWidth", json!(3.5)),
        ("strokeWidth=0", "strokeWidth", json!(1)),
        ("strokeWidth=-2", "strokeWidth", json!(1)),
        ("strokeWidth=wide", "strokeWidth", json!(1)),
        ("dashed=1", "strokeStyle", json!("dashed")),
        ("dashed=0;dashPattern=1 4", "strokeStyle", json!("solid")),
        ("dashed=1;dashPattern=8 10", "strokeStyle", json!("dashed")),
        ("dashed=1;dashPattern=4 4", "strokeStyle", json!("dashed")),
        ("dashed=1;dashPattern=1.5 8", "strokeStyle", json!("dotted")),
        ("dashed=1;dashPattern=3.99", "strokeStyle", json!("dotted")),
        ("dashed=1;dashPattern=x 1", "strokeStyle", json!("dashed")),
        ("sketch=1", "roughness", json!(1)),
        ("sketch=1;jiggle=2.5", "roughness", json!(2.5)),
        ("sketch=1;jiggle=0", "roughness", json!(0)),
        ("sketch=1;jiggle=-1", "roughness", json!(1)),
        ("jiggle=2", "roughness", json!(0)),
        ("opacity=40", "opacity", json!(40)),
        ("opacity=140", "opacity", json!(100)),
        ("opacity=-3", "opacity", json!(0)),
        ("opacity=half", "opacity", json!(100)),
        ("rounded=1", "roundness", json!({"type": 3})),
        ("rhombus;rounded=1", "roundness", json!({"type": 2})),
        ("ellipse;rounded=1", "roundness", Value::Null),
        ("rounded=0", "roundness", Value::Null),
        // Later keys win.
        ("strokeWidth=3;strokeWidth=4", "strokeWidth", json!(4)),
    ] {
        let (scene, _) = export(&shape("a", "", style, BOX));
        assert_eq!(element(&scene, "a")[member], want, "{style} {member}");
    }
}

#[test]
fn the_link_is_kept_when_it_is_one() {
    for (link, want) in [
        (
            "https://example.com/a?b=1",
            json!("https://example.com/a?b=1"),
        ),
        ("http://x.test", json!("http://x.test")),
        ("mailto:a@x.test", json!("mailto:a@x.test")),
        ("ftp://x.test", Value::Null),
        ("data:page/id,abc", Value::Null),
        ("HTTPS://x.test", Value::Null),
    ] {
        let cell = wrapped("a", &format!(r#"label="t" link="{link}""#), "", BOX);
        let (scene, _) = export(&cell);
        assert_eq!(element(&scene, "a")["link"], want, "{link}");
        assert_eq!(element(&scene, "a-label")["link"], Value::Null);
    }
}

#[test]
fn a_shape_with_text_gives_a_bound_text_right_after_it() {
    let cells = [
        shape("a", "Two\nlines!", "fontSize=10;fontColor=#FF0000;fontFamily=Virgil;align=right;verticalAlign=bottom;rotation=90;opacity=50", [100.0, 100.0, 200.0, 100.0]),
        shape("b", "", "ellipse", BOX),
        shape("c", "c", "rhombus", BOX),
    ]
    .concat();
    let (scene, notes) = export(&cells);
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(ids(&scene), ["a", "a-label", "b", "c", "c-label"]);
    assert_eq!(
        element(&scene, "a")["boundElements"],
        json!([{"id": "a-label", "type": "text"}])
    );
    assert_eq!(element(&scene, "b")["boundElements"], json!([]));
    assert_eq!(
        element(&scene, "a-label"),
        &json!({
            "id": "a-label",
            "type": "text",
            // 0.6 x 10 x 6 wide and 1.25 x 10 x 2 high, about (200, 150).
            "x": 182, "y": 137.5, "width": 36, "height": 25,
            "angle": 1.570796,
            "strokeColor": "#ff0000",
            "backgroundColor": "transparent",
            "fillStyle": "solid",
            "strokeWidth": 1,
            "strokeStyle": "solid",
            "roughness": 0,
            "opacity": 50,
            "roundness": null,
            "seed": 0, // replaced below: the hash of the id
            "version": 1,
            "versionNonce": 0,
            "isDeleted": false,
            "updated": 1,
            "locked": false,
            "index": null,
            "link": null,
            "groupIds": [],
            "frameId": null,
            "boundElements": [],
            "text": "Two\nlines!",
            "originalText": "Two\nlines!",
            "lineHeight": 1.25,
            "autoResize": true,
            "fontSize": 10,
            "fontFamily": 1,
            "textAlign": "right",
            "verticalAlign": "bottom",
            "containerId": "a"
        })
        .as_object()
        .map(|o| {
            let mut o = o.clone();
            o.insert(
                "seed".to_owned(),
                element(&scene, "a-label")["seed"].clone(),
            );
            Value::Object(o)
        })
        .unwrap()
    );
    let c = element(&scene, "c-label");
    assert_eq!(c["fontSize"], 12);
    assert_eq!(c["fontFamily"], 2);
    assert_eq!(c["textAlign"], "center");
    assert_eq!(c["verticalAlign"], "middle");
    assert_eq!(c["strokeColor"], "#000000");
    assert_eq!(c["containerId"], "c");
}

#[test]
fn font_names_and_sizes_give_their_members() {
    for (name, number) in [
        ("Virgil", 1),
        ("Helvetica", 2),
        ("Cascadia", 3),
        ("Excalifont", 5),
        ("Nunito", 6),
        ("Lilita One", 7),
        ("Comic Shanns", 8),
        ("Liberation Sans", 9),
        ("Assistant", 10),
        ("Arial", 2),
        ("virgil", 2),
    ] {
        let (scene, _) = export(&shape("a", "x", &format!("fontFamily={name}"), BOX));
        assert_eq!(element(&scene, "a-label")["fontFamily"], number, "{name}");
    }
    for (size, want) in [
        ("20", 20.0),
        ("7.5", 7.5),
        ("0", 12.0),
        ("-4", 12.0),
        ("big", 12.0),
    ] {
        let (scene, _) = export(&shape("a", "x", &format!("fontSize={size}"), BOX));
        assert_eq!(element(&scene, "a-label")["fontSize"], want, "{size}");
    }
}

#[test]
fn the_text_of_a_label_is_read_as_html_only_with_the_key() {
    for (label, style, text, formatting) in [
        ("a<br>b", "html=1", "a\nb", false),
        ("a<br>b", "", "a<br>b", false),
        ("a<br>b", "html=0", "a<br>b", false),
        ("<div>a</div><div>b</div>", "html=1", "a\nb", false),
        ("<p>a &amp; b</p>", "html=1", "a & b", false),
        ("<b>a</b> <i>b</i>", "html=1", "a b", true),
        ("<font color=\"#f00\">a</font>", "html=1", "a", true),
        ("<h1>a</h1>b", "html=1", "a\nb", true),
        ("<br>a<br><br>b<br><br>", "html=1", "a\n\nb", false),
        ("\n\na\n", "", "a", false),
        ("  a\tb  ", "", "  a b  ", false),
        ("&lt;b&gt;&nbsp;&#x41;&quot;", "html=1", "<b> A\"", false),
        ("&lt;b&gt;", "", "&lt;b&gt;", false),
    ] {
        let (scene, notes) = export(&shape("a", label, style, BOX));
        assert_eq!(element(&scene, "a-label")["text"], text, "{label:?}");
        assert_eq!(
            element(&scene, "a-label")["originalText"],
            text,
            "{label:?}"
        );
        let want: &[&str] = if formatting {
            &["approximated a: label formatting is not kept"]
        } else {
            &[]
        };
        assert_eq!(notes, want, "{label:?}");
    }
    // Only tags: no text, but the formatting was removed.
    let (scene, notes) = export(&shape("a", "<b></b><br>", "html=1", BOX));
    assert_eq!(ids(&scene), ["a"]);
    assert_eq!(notes, ["approximated a: label formatting is not kept"]);
}

#[test]
fn a_text_shape_is_the_text_element() {
    let cells = [
        shape("t", "Hello", "text;html=1;whiteSpace=wrap;fontSize=16;fontColor=#00f;rotation=180;opacity=70;strokeColor=#f00;fillColor=#0f0", [1.0, 2.0, 3.0, 4.0]),
        shape("u", "free", "text;align=center;verticalAlign=middle", BOX),
        shape("empty", "<br>", "text;html=1;fontColor=nope", BOX),
    ]
    .concat();
    let (scene, notes) = export(&cells);
    assert_eq!(ids(&scene), ["t", "u"]);
    assert_eq!(notes, ["left out empty: empty text"]);
    let t = element(&scene, "t");
    assert_eq!(t["type"], "text");
    assert_eq!(
        [&t["x"], &t["y"], &t["width"], &t["height"]],
        [&json!(1), &json!(2), &json!(3), &json!(4)]
    );
    assert_eq!(t["text"], "Hello");
    assert_eq!(t["autoResize"], false);
    assert_eq!(t["fontSize"], 16);
    assert_eq!(t["strokeColor"], "#0000ff");
    assert_eq!(t["backgroundColor"], "transparent");
    assert_eq!(t["strokeWidth"], 1);
    assert_eq!(t["roughness"], 0);
    assert_eq!(t["angle"], 3.141593);
    assert_eq!(t["opacity"], 70);
    assert_eq!(t["textAlign"], "left");
    assert_eq!(t["verticalAlign"], "top");
    assert_eq!(t["containerId"], Value::Null);
    let u = element(&scene, "u");
    assert_eq!(u["autoResize"], true);
    assert_eq!(u["textAlign"], "center");
    assert_eq!(u["verticalAlign"], "middle");
}

#[test]
fn an_image_has_its_file() {
    let cells = [
        shape("i", "caption", "shape=image;image=data:image/png,iVBORw0KGgo=;flipH=1;rotation=90;opacity=80;strokeColor=#f00", BOX),
        shape("j", "", "image;image=data:image/svg+xml,PHN2Zz4=;flipV=1", BOX),
    ]
    .concat();
    let (scene, notes) = export(&cells);
    assert_eq!(notes, ["approximated i: label of an image is not exported"]);
    assert_eq!(ids(&scene), ["i", "j"]);
    let i = element(&scene, "i");
    assert_eq!(i["type"], "image");
    assert_eq!(i["fileId"], "i");
    assert_eq!(i["status"], "saved");
    assert_eq!(i["scale"], json!([-1, 1]));
    assert_eq!(i["crop"], Value::Null);
    assert_eq!(i["roundness"], Value::Null);
    assert_eq!(i["strokeColor"], "transparent");
    assert_eq!(i["backgroundColor"], "transparent");
    assert_eq!(i["fillStyle"], "solid");
    assert_eq!(i["strokeWidth"], 1);
    assert_eq!(i["strokeStyle"], "solid");
    assert_eq!(i["roughness"], 0);
    assert_eq!(i["opacity"], 80);
    assert_eq!(i["angle"], 1.570796);
    assert_eq!(element(&scene, "j")["scale"], json!([1, -1]));
    assert_eq!(
        scene["files"],
        json!({
            "i": {"id": "i", "mimeType": "image/png", "dataURL": "data:image/png;base64,iVBORw0KGgo=", "created": 1},
            "j": {"id": "j", "mimeType": "image/svg+xml", "dataURL": "data:image/svg+xml;base64,PHN2Zz4=", "created": 1}
        })
    );
}

#[test]
fn an_edge_is_its_path() {
    let cells = [
        shape("g", "", "", [100.0, 50.0, 500.0, 500.0]),
        edge_in(
            "e",
            "g",
            "",
            "endArrow=none;curved=1;strokeColor=#00ff00;strokeWidth=2;dashed=1;sketch=1;jiggle=2;opacity=60;fillColor=#ff0000;rotation=45",
            "",
            &[point(10.0, 20.0, "sourcePoint"), point(-30.0, 80.0, "targetPoint"), waypoints(&[[60.0, 20.0], [60.0, 80.0]])].concat(),
        ),
    ]
    .concat();
    let (scene, notes) = export(&cells);
    assert!(notes.is_empty(), "{notes:?}");
    let e = element(&scene, "e");
    assert_eq!(e["type"], "line");
    assert_eq!([&e["x"], &e["y"]], [&json!(110), &json!(70)]);
    assert_eq!(e["points"], json!([[0, 0], [50, 0], [50, 60], [-40, 60]]));
    assert_eq!([&e["width"], &e["height"]], [&json!(90), &json!(60)]);
    assert_eq!(e["angle"], 0);
    assert_eq!(e["strokeColor"], "#00ff00");
    assert_eq!(e["backgroundColor"], "transparent");
    assert_eq!(e["fillStyle"], "solid");
    assert_eq!(e["strokeWidth"], 2);
    assert_eq!(e["strokeStyle"], "dashed");
    assert_eq!(e["roughness"], 2);
    assert_eq!(e["opacity"], 60);
    assert_eq!(e["roundness"], json!({"type": 2}));
    assert_eq!(e["elbowed"], false);
    assert_eq!(e["lastCommittedPoint"], Value::Null);
    assert_eq!(e["startArrowhead"], Value::Null);
    assert_eq!(e["endArrowhead"], Value::Null);
    assert_eq!(e["startBinding"], Value::Null);
    assert_eq!(e["endBinding"], Value::Null);
    assert_eq!(e["groupIds"], json!(["g"]));
}

#[test]
fn a_curved_edge_needs_three_points_to_be_round() {
    let ends = [
        point(0.0, 0.0, "sourcePoint"),
        point(10.0, 0.0, "targetPoint"),
    ]
    .concat();
    let (scene, _) = export(&edge("e", "", "curved=1", "", &ends));
    assert_eq!(element(&scene, "e")["roundness"], Value::Null);
    let (scene, _) = export(&edge(
        "e",
        "",
        "",
        "",
        &[ends, waypoints(&[[5.0, 5.0]])].concat(),
    ));
    assert_eq!(element(&scene, "e")["roundness"], Value::Null);
}

#[test]
fn an_attached_end_is_where_the_line_from_the_centre_leaves_the_box() {
    let cells = [
        shape("a", "", "", [0.0, 0.0, 100.0, 40.0]),
        shape("b", "", "ellipse", [300.0, 0.0, 100.0, 40.0]),
        // Both ends attached, no waypoints: each end faces the other centre.
        edge("ab", "", "", r#"source="a" target="b""#, ""),
        // A waypoint above a: the line leaves through the top side.
        edge(
            "up",
            "",
            "",
            r#"source="a""#,
            &[
                point(50.0, -200.0, "targetPoint"),
                waypoints(&[[60.0, -80.0]]),
            ]
            .concat(),
        ),
        // The neighbouring point inside the box, and the centre itself.
        edge(
            "in",
            "",
            "",
            r#"source="a""#,
            &point(60.0, 25.0, "targetPoint"),
        ),
        edge(
            "mid",
            "",
            "",
            r#"target="a""#,
            &point(50.0, 20.0, "sourcePoint"),
        ),
        // On the border: the border point.
        edge(
            "on",
            "",
            "",
            r#"source="a""#,
            &point(100.0, 30.0, "targetPoint"),
        ),
        // A source point of an attached end is not used.
        edge(
            "pt",
            "",
            "",
            r#"source="a""#,
            &[
                point(-500.0, -500.0, "sourcePoint"),
                point(250.0, 20.0, "targetPoint"),
            ]
            .concat(),
        ),
        // Both ends on one shape.
        edge("loop", "", "", r#"source="a" target="a""#, ""),
    ]
    .concat();
    let (scene, notes) = export(&cells);
    assert!(notes.is_empty(), "{notes:?}");
    let path = |id: &str| {
        let e = element(&scene, id);
        let (x, y) = (e["x"].as_f64().unwrap(), e["y"].as_f64().unwrap());
        e["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| [x + p[0].as_f64().unwrap(), y + p[1].as_f64().unwrap()])
            .collect::<Vec<_>>()
    };
    assert_eq!(path("ab"), [[100.0, 20.0], [300.0, 20.0]]);
    // From (50, 20) towards (60, -80): 20 up is 2 across.
    assert_eq!(path("up"), [[52.0, 0.0], [60.0, -80.0], [50.0, -200.0]]);
    assert_eq!(path("in"), [[50.0, 20.0], [60.0, 25.0]]);
    assert_eq!(path("mid"), [[50.0, 20.0], [50.0, 20.0]]);
    assert_eq!(path("on"), [[100.0, 30.0], [100.0, 30.0]]);
    assert_eq!(path("pt"), [[100.0, 20.0], [250.0, 20.0]]);
    assert_eq!(path("loop"), [[50.0, 20.0], [50.0, 20.0]]);
    assert_eq!(
        element(&scene, "ab")["startBinding"],
        json!({"elementId": "a", "focus": 0, "gap": 1})
    );
    assert_eq!(
        element(&scene, "ab")["endBinding"],
        json!({"elementId": "b", "focus": 0, "gap": 1})
    );
    assert_eq!(element(&scene, "up")["endBinding"], Value::Null);
    assert_eq!(
        element(&scene, "a")["boundElements"],
        json!([
            {"id": "ab", "type": "arrow"},
            {"id": "up", "type": "arrow"},
            {"id": "in", "type": "arrow"},
            {"id": "mid", "type": "arrow"},
            {"id": "on", "type": "arrow"},
            {"id": "pt", "type": "arrow"},
            {"id": "loop", "type": "arrow"}
        ])
    );
    assert_eq!(
        element(&scene, "b")["boundElements"],
        json!([{"id": "ab", "type": "arrow"}])
    );
}

#[test]
fn a_line_is_attached_without_bindings() {
    let cells = [
        shape("a", "", "", [0.0, 0.0, 100.0, 40.0]),
        edge(
            "l",
            "",
            "endArrow=none",
            r#"source="a""#,
            &point(250.0, 20.0, "targetPoint"),
        ),
    ]
    .concat();
    let (scene, _) = export(&cells);
    let l = element(&scene, "l");
    assert_eq!(l["type"], "line");
    assert_eq!([&l["x"], &l["y"]], [&json!(100), &json!(20)]);
    assert_eq!(l["startBinding"], Value::Null);
    assert_eq!(element(&scene, "a")["boundElements"], json!([]));
}

#[test]
fn an_end_is_attached_only_to_a_shape_that_gives_an_element_other_than_a_frame() {
    let cells = [
        shape("f", "", "container=1", [0.0, 0.0, 400.0, 400.0]),
        shape_in("grp", "f", "", "group", [10.0, 10.0, 100.0, 100.0]),
        shape_in("t", "grp", "", "text", [0.0, 0.0, 10.0, 10.0]),
        shape_in("r", "grp", "", "", [0.0, 0.0, 50.0, 50.0]),
        shape("hidden", "", "", BOX).replace("vertex=\"1\"", "vertex=\"1\" visible=\"0\""),
        edge(
            "other",
            "",
            "",
            "",
            &[
                point(0.0, 0.0, "sourcePoint"),
                point(9.0, 9.0, "targetPoint"),
            ]
            .concat(),
        ),
        edge(
            "to-frame",
            "",
            "",
            r#"source="f""#,
            &point(1.0, 1.0, "targetPoint"),
        ),
        edge(
            "to-group",
            "",
            "",
            r#"source="grp""#,
            &point(1.0, 1.0, "targetPoint"),
        ),
        edge(
            "to-empty",
            "",
            "",
            r#"target="t""#,
            &point(1.0, 1.0, "sourcePoint"),
        ),
        edge(
            "to-hidden",
            "",
            "",
            r#"source="hidden""#,
            &point(1.0, 1.0, "targetPoint"),
        ),
        edge(
            "to-edge",
            "",
            "",
            r#"source="other""#,
            &point(1.0, 1.0, "targetPoint"),
        ),
        edge(
            "to-nothing",
            "",
            "",
            r#"source="missing""#,
            &point(1.0, 1.0, "targetPoint"),
        ),
        edge("bare", "", "", "", ""),
        edge(
            "to-frame-with-point",
            "",
            "",
            r#"source="f""#,
            &[
                point(5.0, 5.0, "sourcePoint"),
                point(1.0, 1.0, "targetPoint"),
            ]
            .concat(),
        ),
        r#"<mxCell id="no-geometry" edge="1" parent="1" source="r" target="r"/>"#.to_owned(),
    ]
    .concat();
    let (scene, notes) = export(&cells);
    assert_eq!(
        notes,
        [
            "left out t: empty text",
            "left out to-frame: no points",
            "left out to-group: no points",
            "left out to-empty: no points",
            "left out to-hidden: no points",
            "left out to-edge: no points",
            "left out to-nothing: no points",
            "left out bare: no points",
        ]
    );
    assert_eq!(
        ids(&scene),
        ["r", "f", "other", "to-frame-with-point", "no-geometry"]
    );
    let e = element(&scene, "to-frame-with-point");
    assert_eq!(e["startBinding"], Value::Null);
    assert_eq!([&e["x"], &e["y"]], [&json!(5), &json!(5)]);
    assert_eq!(
        element(&scene, "no-geometry")["points"],
        json!([[0, 0], [0, 0]])
    );
}

#[test]
fn arrowheads_follow_the_table() {
    for (marker, full, outline) in [
        ("none", None, None),
        ("open", Some("arrow"), Some("arrow")),
        ("openThin", Some("arrow"), Some("arrow")),
        ("classic", Some("triangle"), Some("triangle_outline")),
        ("classicThin", Some("triangle"), Some("triangle_outline")),
        ("block", Some("triangle"), Some("triangle_outline")),
        ("blockThin", Some("triangle"), Some("triangle_outline")),
        ("oval", Some("circle"), Some("circle_outline")),
        ("diamond", Some("diamond"), Some("diamond_outline")),
        ("diamondThin", Some("diamond"), Some("diamond_outline")),
        ("baseDash", Some("bar"), Some("bar")),
        ("dash", Some("bar"), Some("bar")),
        ("ERone", Some("crowfoot_one"), Some("crowfoot_one")),
        ("ERmany", Some("crowfoot_many"), Some("crowfoot_many")),
        (
            "ERoneToMany",
            Some("crowfoot_one_or_many"),
            Some("crowfoot_one_or_many"),
        ),
        (
            "ERmandOne",
            Some("cardinality_exactly_one"),
            Some("cardinality_exactly_one"),
        ),
        (
            "ERzeroToOne",
            Some("cardinality_zero_or_one"),
            Some("cardinality_zero_or_one"),
        ),
        (
            "ERzeroToMany",
            Some("cardinality_zero_or_many"),
            Some("cardinality_zero_or_many"),
        ),
    ] {
        let ends = [
            point(0.0, 0.0, "sourcePoint"),
            point(10.0, 0.0, "targetPoint"),
        ]
        .concat();
        for (fill, want) in [
            ("", full),
            ("startFill=1;endFill=1;", full),
            ("startFill=0;endFill=0;", outline),
        ] {
            let style = format!("{fill}startArrow={marker};endArrow={marker}");
            let (scene, notes) = export(&edge("e", "", &style, "", &ends));
            assert!(notes.is_empty(), "{notes:?}");
            let e = element(&scene, "e");
            let want = want.map_or(Value::Null, |w| json!(w));
            assert_eq!(e["startArrowhead"], want, "{style}");
            assert_eq!(e["endArrowhead"], want, "{style}");
            assert_eq!(e["type"], if marker == "none" { "line" } else { "arrow" });
        }
    }
}

#[test]
fn the_default_markers_are_none_and_classic() {
    let ends = [
        point(0.0, 0.0, "sourcePoint"),
        point(10.0, 0.0, "targetPoint"),
    ]
    .concat();
    let (scene, _) = export(&edge("e", "", "", "", &ends));
    let e = element(&scene, "e");
    assert_eq!(e["type"], "arrow");
    assert_eq!(e["startArrowhead"], Value::Null);
    assert_eq!(e["endArrowhead"], "triangle");
    let (scene, _) = export(&edge(
        "e",
        "",
        "startArrow=oval;endArrow=none;startFill=0",
        "",
        &ends,
    ));
    let e = element(&scene, "e");
    assert_eq!(e["type"], "arrow");
    assert_eq!(e["startArrowhead"], "circle_outline");
    assert_eq!(e["endArrowhead"], Value::Null);
}

#[test]
fn an_unknown_marker_is_an_arrow_with_a_note_for_each_end() {
    let ends = [
        point(0.0, 0.0, "sourcePoint"),
        point(10.0, 0.0, "targetPoint"),
    ]
    .concat();
    let (scene, notes) = export(&edge(
        "e",
        "",
        "startArrow=cross;endArrow=a123456789b123456789c123456789d123456789e;edgeStyle=orthogonalEdgeStyle;strokeColor=nope",
        "",
        &ends,
    ));
    let e = element(&scene, "e");
    assert_eq!(e["startArrowhead"], "arrow");
    assert_eq!(e["endArrowhead"], "arrow");
    assert_eq!(
        notes,
        [
            "approximated e: arrowhead cross drawn as an arrow",
            "approximated e: arrowhead a123456789b123456789c123456789d123456789 drawn as an arrow",
            "approximated e: route drawn straight",
            "approximated e: colour not understood",
        ]
    );
    // With a waypoint the route is not said to be straight.
    let (_, notes) = export(&edge(
        "e",
        "",
        "edgeStyle=orthogonalEdgeStyle",
        "",
        &[ends, waypoints(&[[5.0, 5.0]])].concat(),
    ));
    assert!(notes.is_empty(), "{notes:?}");
}

#[test]
fn the_text_of_an_edge_sits_at_half_its_length() {
    let geometry = [
        point(0.0, 0.0, "sourcePoint"),
        point(100.0, 300.0, "targetPoint"),
        waypoints(&[[100.0, 0.0]]),
    ]
    .concat();
    let cells = [
        edge(
            "arrow",
            "ab\nc",
            "fontSize=10;rotation=90;opacity=50",
            "",
            &geometry,
        ),
        edge("line", "ab\nc", "endArrow=none;fontSize=10", "", &geometry),
    ]
    .concat();
    let (scene, notes) = export(&cells);
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(ids(&scene), ["arrow", "arrow-label", "line", "line-label"]);
    assert_eq!(
        element(&scene, "arrow")["boundElements"],
        json!([{"id": "arrow-label", "type": "text"}])
    );
    assert_eq!(element(&scene, "line")["boundElements"], json!([]));
    let t = element(&scene, "arrow-label");
    assert_eq!(t["containerId"], "arrow");
    // Half of 400 is at (100, 100); the text is 12 by 25.
    assert_eq!(
        [&t["x"], &t["y"], &t["width"], &t["height"]],
        [&json!(94), &json!(87.5), &json!(12), &json!(25)]
    );
    assert_eq!(t["angle"], 0);
    assert_eq!(t["opacity"], 50);
    assert_eq!(t["textAlign"], "center");
    assert_eq!(t["verticalAlign"], "middle");
    let t = element(&scene, "line-label");
    assert_eq!(t["containerId"], Value::Null);
    assert_eq!(t["x"], 94);
}

#[test]
fn a_shape_on_an_edge_is_left_out_with_what_is_below_it() {
    let ends = [
        point(0.0, 0.0, "sourcePoint"),
        point(10.0, 0.0, "targetPoint"),
    ]
    .concat();
    let cells = [
        edge("e", "", "", "", &ends),
        shape_in(
            "lab",
            "e",
            "label",
            "edgeLabel;html=1;fontColor=nope;shape=cloud",
            BOX,
        ),
        shape_in("under", "lab", "x", "", BOX),
        edge_in("under-edge", "lab", "", "", "", &ends),
        edge_in("on-edge", "e", "", "", "", &ends),
        edge(
            "to-label",
            "",
            "",
            r#"source="lab""#,
            &point(1.0, 1.0, "targetPoint"),
        ),
    ]
    .concat();
    let (scene, notes) = export(&cells);
    assert_eq!(ids(&scene), ["e", "on-edge"]);
    assert_eq!(
        notes,
        [
            "left out lab: label cell of an edge is not exported",
            "left out to-label: no points"
        ]
    );
}

#[test]
fn hidden_cells_are_dropped_with_everything_below_them() {
    let hide = |cell: String| cell.replacen("<mxCell ", "<mxCell visible=\"0\" ", 1);
    let cells = [
        hide(shape("h", "x", "shape=cloud", BOX)),
        shape_in("under", "h", "", "strokeColor=nope", BOX),
        r#"<mxCell id="2" parent="0" visible="0"/>"#.to_owned(),
        shape_in("on-hidden-layer", "2", "", "", BOX),
        r#"<mxCell id="3" parent="0"/>"#.to_owned(),
        shape_in("on-second-layer", "3", "", "", BOX),
        shape("locked", "", "locked=1", BOX),
        shape("folded", "", "", BOX).replacen("<mxCell ", "<mxCell collapsed=\"1\" ", 1),
        shape_in("in-folded", "folded", "", "", BOX),
    ]
    .concat();
    let (scene, notes) = export(&cells);
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(
        ids(&scene),
        ["locked", "folded", "in-folded", "on-second-layer"]
    );
}

#[test]
fn groups_are_the_shapes_with_elements_below_them() {
    let ends = [
        point(0.0, 0.0, "sourcePoint"),
        point(10.0, 0.0, "targetPoint"),
    ]
    .concat();
    let cells = [
        shape("g", "", "group", [100.0, 100.0, 300.0, 300.0]),
        shape_in("box", "g", "title", "", [10.0, 10.0, 200.0, 200.0]),
        shape_in("leaf", "box", "x", "", [5.0, 5.0, 20.0, 20.0]),
        edge_in("wire", "box", "w", "", "", &ends),
        shape_in("alone", "g", "", "ellipse", [0.0, 0.0, 5.0, 5.0]),
        shape("empty-group", "", "group", BOX),
        shape("holder", "", "", BOX),
        shape_in("gone", "holder", "", "text", BOX),
        shape("words", "", "text", BOX),
        shape_in("kept", "words", "", "", BOX),
    ]
    .concat();
    let (scene, notes) = export(&cells);
    assert_eq!(
        notes,
        ["left out gone: empty text", "left out words: empty text"]
    );
    assert_eq!(
        ids(&scene),
        [
            "box",
            "box-label",
            "leaf",
            "leaf-label",
            "wire",
            "wire-label",
            "alone",
            "holder",
            "kept"
        ]
    );
    for (id, groups) in [
        ("box", json!(["box", "g"])),
        ("box-label", json!(["box", "g"])),
        ("leaf", json!(["box", "g"])),
        ("leaf-label", json!(["box", "g"])),
        ("wire", json!(["box", "g"])),
        ("wire-label", json!(["box", "g"])),
        ("alone", json!(["g"])),
        ("holder", json!([])),
        ("kept", json!(["words"])),
    ] {
        assert_eq!(element(&scene, id)["groupIds"], groups, "{id}");
    }
    // Absolute geometry through the group.
    assert_eq!(element(&scene, "leaf")["x"], 115);
}

#[test]
fn a_frame_comes_after_the_last_element_in_it() {
    let ends = [
        point(0.0, 0.0, "sourcePoint"),
        point(10.0, 0.0, "targetPoint"),
    ]
    .concat();
    let cells = [
        shape("before", "", "", BOX),
        wrapped(
            "f",
            r#"label="Frame" excalidrawId="frame-one""#,
            "container=1",
            [100.0, 100.0, 400.0, 400.0],
        ),
        shape_in("in", "f", "t", "", [10.0, 10.0, 50.0, 50.0]),
        shape_in("grp", "f", "", "group", [100.0, 100.0, 50.0, 50.0]),
        shape_in("deep", "grp", "", "text", [1.0, 1.0, 5.0, 5.0])
            .replace("value=\"\"", "value=\"d\""),
        edge_in("wire", "f", "", "", "", &ends),
        shape("after", "", "", BOX),
        shape("empty-frame", "", "container=1", BOX),
        shape("last", "", "", BOX),
    ]
    .concat();
    let (scene, notes) = export(&cells);
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(
        ids(&scene),
        [
            "before",
            "in",
            "in-label",
            "deep",
            "wire",
            "frame-one",
            "after",
            "empty-frame",
            "last"
        ]
    );
    for id in ["in", "in-label", "deep", "wire"] {
        assert_eq!(element(&scene, id)["frameId"], "frame-one", "{id}");
    }
    for id in ["before", "frame-one", "after", "last"] {
        assert_eq!(element(&scene, id)["frameId"], Value::Null, "{id}");
    }
    assert_eq!(element(&scene, "in")["groupIds"], json!([]));
    assert_eq!(element(&scene, "deep")["groupIds"], json!(["grp"]));
    assert_eq!(element(&scene, "deep")["x"], 201);
    assert_eq!(element(&scene, "wire")["x"], 100);
    assert_eq!(element(&scene, "frame-one")["name"], "Frame");
}

#[test]
fn ids_come_from_the_attribute_and_stay_unique() {
    let cells = [
        wrapped("c1", r#"label="t" excalidrawId="same""#, "", BOX),
        wrapped("c2", r#"label="" excalidrawId="same""#, "", BOX),
        wrapped("c3", r#"label="" excalidrawId="same-label""#, "", BOX),
        wrapped("c4", r#"label="t" excalidrawId="same""#, "ellipse", BOX),
        wrapped("c5", r#"label="" excalidrawId="""#, "", BOX),
        wrapped("same-2", r#"label="""#, "", BOX),
        wrapped(
            "c7",
            r#"label="" excalidrawId="same""#,
            "image;image=data:image/png,AAAA",
            BOX,
        ),
        edge("arrow", "", "", r#"source="c4" target="c7""#, ""),
    ]
    .concat();
    let (scene, notes) = export(&cells);
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(
        ids(&scene),
        [
            "same",
            "same-label",
            "same-2",
            "same-label-2",
            "same-3",
            "same-3-label",
            "c5",
            "same-2-2",
            "same-4",
            "arrow"
        ]
    );
    assert_eq!(
        element(&scene, "same")["boundElements"][0]["id"],
        "same-label"
    );
    assert_eq!(element(&scene, "same-label")["containerId"], "same");
    assert_eq!(element(&scene, "same-3-label")["containerId"], "same-3");
    assert_eq!(element(&scene, "same-4")["fileId"], "same-4");
    assert!(scene["files"]["same-4"].is_object());
    assert_eq!(
        element(&scene, "arrow")["startBinding"]["elementId"],
        "same-3"
    );
    assert_eq!(
        element(&scene, "arrow")["endBinding"]["elementId"],
        "same-4"
    );
    // The seed of an element without one kept is the hash of its own id.
    assert_ne!(
        element(&scene, "same")["seed"],
        element(&scene, "same-2")["seed"]
    );
}

#[test]
fn notes_come_in_document_order_and_in_the_order_of_the_contract() {
    let cells = [
        shape("g", "", "", [0.0, 0.0, 10.0, 10.0]),
        shape(
            "z",
            "<i>t</i>",
            "shape=cloud;html=1;strokeColor=nope;fontColor=nope",
            BOX,
        ),
        shape_in("child", "g", "", "shape=step", BOX),
        shape(
            "pic",
            "<u>t</u>",
            "image;html=1;image=x;fillColor=nope",
            BOX,
        ),
        shape("control", "", "shape=a\tb", BOX).replace("a\tb", "a&#9;b"),
    ]
    .concat();
    let (_, notes) = export(&cells);
    assert_eq!(
        notes,
        [
            "approximated z: shape cloud drawn as an image",
            "approximated child: shape step drawn as an image",
            "approximated pic: image is not embedded",
            "approximated pic: label formatting is not kept",
            "approximated pic: colour not understood",
            "approximated control: shape a?b drawn as an image",
        ]
    );
}

#[test]
fn text_with_quotes_and_controls_is_written_as_json() {
    let (scene, _) = export(&shape(
        "a",
        "say \"hi\" \\ \u{e9}\u{6f22}\u{1f600}",
        "",
        BOX,
    ));
    assert_eq!(
        element(&scene, "a-label")["text"],
        "say \"hi\" \\ \u{e9}\u{6f22}\u{1f600}"
    );
}

#[test]
fn deep_nesting_and_many_equal_ids_end() {
    // A chain of shapes, each in the one before.
    let mut cells = String::new();
    for n in 0..1500 {
        let parent = if n == 0 {
            "1".to_owned()
        } else {
            format!("n{}", n - 1)
        };
        cells.push_str(&shape_in(
            &format!("n{n}"),
            &parent,
            "",
            "",
            [1.0, 1.0, 5.0, 5.0],
        ));
    }
    let (scene, notes) = export(&cells);
    assert!(notes.is_empty());
    assert_eq!(elements(&scene).len(), 1500);
    let last = element(&scene, "n1499");
    assert_eq!(last["x"], 1500);
    assert_eq!(last["groupIds"].as_array().unwrap().len(), 1499);
    assert_eq!(last["groupIds"][0], "n1498");
    assert_eq!(element(&scene, "n0")["groupIds"], json!(["n0"]));

    // Many cells that ask for one id.
    let cells: String = (0..20000)
        .map(|n| wrapped(&format!("c{n}"), r#"label="" excalidrawId="same""#, "", BOX))
        .collect();
    let (scene, _) = export(&cells);
    let all = ids(&scene);
    assert_eq!(all.len(), 20000);
    assert_eq!(all[0], "same");
    assert_eq!(all[1], "same-2");
    assert_eq!(all[19999], "same-20000");
}

#[test]
fn cells_that_do_not_hang_from_a_layer_are_not_exported() {
    use diagrove_model::{Element, ElementKind, Page};
    let cell = |id: &str, parent: Option<&str>, kind: ElementKind| Element {
        id: id.to_owned(),
        parent: parent.map(str::to_owned),
        kind,
        label: String::new(),
        style: diagrove_style::Style::default(),
        geometry: None,
        source: None,
        target: None,
        visible: true,
        connectable: true,
        collapsed: false,
        metadata: Vec::new(),
        passthrough: Vec::new(),
    };
    let mut page = Page::new("p".to_owned(), "P".to_owned());
    // No root at all.
    page.push(cell("a", Some("1"), ElementKind::Shape));
    assert!(diagrove_excalidraw::export(&page)
        .scene
        .contains(r#""elements":[]"#));

    // A root that is its own grandparent, a ring of two shapes, a shape under a
    // missing cell, a shape that is a layer, and a cell that is neither shape nor
    // edge with a shape under it.
    let mut page = Page::new("p".to_owned(), "P".to_owned());
    page.root = Some("0".to_owned());
    page.push(cell("0", Some("1"), ElementKind::Structural));
    page.push(cell("1", Some("0"), ElementKind::Structural));
    page.push(cell("ring-a", Some("ring-b"), ElementKind::Shape));
    page.push(cell("ring-b", Some("ring-a"), ElementKind::Shape));
    page.push(cell("lost", Some("nowhere"), ElementKind::Shape));
    page.push(cell("layer-shape", Some("0"), ElementKind::Shape));
    page.push(cell(
        "on-layer-shape",
        Some("layer-shape"),
        ElementKind::Shape,
    ));
    page.push(cell("plain", Some("1"), ElementKind::Structural));
    page.push(cell("under-plain", Some("plain"), ElementKind::Shape));
    page.push(cell("kept", Some("1"), ElementKind::Shape));
    let exported = diagrove_excalidraw::export(&page);
    let scene: Value = serde_json::from_str(&exported.scene).unwrap();
    assert_eq!(ids(&scene), ["kept", "on-layer-shape"]);
    assert!(exported.notes.is_empty());
}
