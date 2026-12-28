//! What each element becomes (docs/specs/07-excalidraw.md, "What each element
//! becomes"): shapes, style keys, text, edges, images, frames, groups, order and IDs.

mod common;

use common::*;
use diagrove_geom::Point;
use diagrove_model::ElementKind;

const BOX: &str = "whiteSpace=wrap;html=1;strokeColor=#1e1e1e;fillColor=none;strokeWidth=2;\
                   sketch=1;curveFitting=1;jiggle=1";

#[track_caller]
fn style_of_one(el: &str) -> std::collections::BTreeSet<String> {
    let r = elements(el);
    style_of(cell(&r, "a"))
}

#[track_caller]
fn value(el: &str, key: &str) -> Option<String> {
    let r = elements(el);
    cell(&r, "a").style.get(key).map(str::to_owned)
}

#[test]
fn rectangle_ellipse_diamond_stickynote() {
    let r = elements(
        r##"{"id":"r","type":"rectangle","x":10,"y":20,"width":100,"height":50},
           {"id":"s","type":"stickynote","x":10,"y":20,"width":100,"height":50},
           {"id":"e","type":"ellipse"},
           {"id":"d","type":"diamond"},
           {"id":"dr","type":"diamond","roundness":{"type":2}}"##,
    );
    assert_style(cell(&r, "r"), &format!("rounded=0;{BOX}"));
    assert_style(cell(&r, "s"), &format!("rounded=0;{BOX}"));
    assert_style(cell(&r, "e"), &format!("ellipse;{BOX}"));
    assert_style(cell(&r, "d"), &format!("rhombus;rounded=0;{BOX}"));
    assert_style(cell(&r, "dr"), &format!("rhombus;rounded=1;{BOX}"));
    for c in cells(&r) {
        assert_eq!(c.kind, ElementKind::Shape);
        assert!(c.connectable && c.visible && !c.collapsed);
    }
    let g = cell(&r, "r").geometry.clone().unwrap();
    assert_eq!((g.x, g.y, g.width, g.height), (10.0, 20.0, 100.0, 50.0));
    assert!(!g.relative);
}

#[test]
fn rectangle_corner_radius() {
    let arc = |el: &str| value(el, "arcSize");
    let rect = |w: f64, h: f64, roundness: &str| {
        format!(
            r##"{{"id":"a","type":"rectangle","width":{w},"height":{h},"roundness":{roundness}}}"##
        )
    };
    // Type 3: the fixed radius (32, or the given value) when the smaller side is
    // more than four times it, else a quarter of the smaller side.
    assert_eq!(
        arc(&rect(200.0, 129.0, r##"{"type":3}"##)).as_deref(),
        Some("64")
    );
    assert_eq!(
        arc(&rect(200.0, 128.0, r##"{"type":3}"##)).as_deref(),
        Some("64")
    );
    assert_eq!(
        arc(&rect(200.0, 100.0, r##"{"type":3}"##)).as_deref(),
        Some("50")
    );
    assert_eq!(
        arc(&rect(200.0, 100.0, r##"{"type":3,"value":10}"##)).as_deref(),
        Some("20")
    );
    assert_eq!(
        arc(&rect(200.0, 40.0, r##"{"type":3,"value":10}"##)).as_deref(),
        Some("20")
    );
    assert_eq!(
        arc(&rect(200.0, 41.0, r##"{"type":3,"value":10.5}"##)).as_deref(),
        Some("20.5")
    );
    assert_eq!(
        arc(&rect(200.0, 300.0, r##"{"type":3,"value":0}"##)).as_deref(),
        Some("64")
    );
    assert_eq!(
        arc(&rect(200.0, 300.0, r##"{"type":3,"value":-5}"##)).as_deref(),
        Some("64")
    );
    assert_eq!(
        arc(&rect(200.0, 300.0, r##"{"type":3,"value":"9"}"##)).as_deref(),
        Some("64")
    );
    // Any other type: a quarter of the smaller side.
    assert_eq!(
        arc(&rect(200.0, 300.0, r##"{"type":2}"##)).as_deref(),
        Some("100")
    );
    assert_eq!(
        arc(&rect(200.0, 300.0, r##"{"type":1,"value":10}"##)).as_deref(),
        Some("100")
    );
    assert_eq!(arc(&rect(30.0, 15.0, "{}")).as_deref(), Some("7.5"));
    // The smaller side of a box with a negative size is its size made positive.
    assert_eq!(
        arc(&rect(-200.0, -300.0, r##"{"type":2}"##)).as_deref(),
        Some("100")
    );
    let s = style_of_one(&rect(200.0, 300.0, r##"{"type":2}"##));
    assert!(s.contains("rounded=1") && s.contains("absoluteArcSize=1"));
    assert_eq!(arc(&rect(10.0, 10.0, "null")), None);
}

#[test]
fn negative_sizes_move_the_corner() {
    let r = elements(
        r##"{"id":"a","type":"rectangle","x":100,"y":50,"width":-30,"height":-20},
           {"id":"b","type":"text","x":1,"y":2,"width":-3,"height":4}"##,
    );
    let g = cell(&r, "a").geometry.clone().unwrap();
    assert_eq!((g.x, g.y, g.width, g.height), (70.0, 30.0, 30.0, 20.0));
    let g = cell(&r, "b").geometry.clone().unwrap();
    assert_eq!((g.x, g.y, g.width, g.height), (-2.0, 2.0, 3.0, 4.0));
}

#[test]
fn colours() {
    let el = |stroke: &str, fill: &str| {
        format!(
            r##"{{"id":"a","type":"rectangle","strokeColor":"{stroke}","backgroundColor":"{fill}"}}"##
        )
    };
    let s = style_of_one(&el("#F0A", "#AbCdEf"));
    assert!(s.contains("strokeColor=#ff00aa") && s.contains("fillColor=#abcdef"));
    let s = style_of_one(&el("#F0A8", "#AbCdEf12"));
    assert!(s.contains("strokeColor=#ff00aa") && s.contains("fillColor=#abcdef"));
    let s = style_of_one(&el("transparent", "transparent"));
    assert!(s.contains("strokeColor=none") && s.contains("fillColor=none"));
    // Not understood: the default of the member, and one note for the element.
    let r = elements(&el("red", "rgb(1,2,3)"));
    let s = style_of(cell(&r, "a"));
    assert!(s.contains("strokeColor=#1e1e1e") && s.contains("fillColor=none"));
    assert_eq!(r.notes, ["approximated a: colour not understood"]);
}

#[test]
fn fill_style_only_with_a_fill() {
    let fill = |style: &str, colour: &str| {
        value(
            &format!(
                r##"{{"id":"a","type":"ellipse","fillStyle":{style},"backgroundColor":"{colour}"}}"##
            ),
            "fillStyle",
        )
    };
    assert_eq!(fill("\"hachure\"", "#ff0000").as_deref(), Some("hachure"));
    assert_eq!(
        fill("\"cross-hatch\"", "#ff0000").as_deref(),
        Some("cross-hatch")
    );
    assert_eq!(fill("\"zigzag\"", "#ff0000").as_deref(), Some("zigzag"));
    assert_eq!(fill("\"solid\"", "#ff0000").as_deref(), Some("solid"));
    assert_eq!(fill("\"dots\"", "#ff0000").as_deref(), Some("hachure"));
    assert_eq!(fill("\"\"", "#ff0000").as_deref(), Some("hachure"));
    // Missing or not a string: the default, solid.
    assert_eq!(fill("null", "#ff0000").as_deref(), Some("solid"));
    assert_eq!(fill("5", "#ff0000").as_deref(), Some("solid"));
    assert_eq!(fill("\"hachure\"", "transparent"), None);
    assert_eq!(fill("\"hachure\"", "nonsense"), None);
}

#[test]
fn stroke_width_and_dashes() {
    let s =
        style_of_one(r##"{"id":"a","type":"rectangle","strokeWidth":4,"strokeStyle":"dashed"}"##);
    assert!(s.contains("strokeWidth=4"));
    assert!(s.contains("dashed=1") && s.contains("fixDash=1") && s.contains("dashPattern=8 12"));
    let s =
        style_of_one(r##"{"id":"a","type":"rectangle","strokeWidth":0.5,"strokeStyle":"dotted"}"##);
    assert!(s.contains("strokeWidth=0.5"));
    assert!(s.contains("dashed=1") && s.contains("fixDash=1") && s.contains("dashPattern=1.5 6.5"));
    for other in ["solid", "", "Dashed", "wavy"] {
        let s = style_of_one(&format!(
            r##"{{"id":"a","type":"rectangle","strokeStyle":"{other}"}}"##
        ));
        assert!(!s
            .iter()
            .any(|k| k.starts_with("dash") || k.starts_with("fixDash")));
    }
}

#[test]
fn roughness_opacity_rotation() {
    assert_eq!(
        value(r##"{"id":"a","type":"rectangle","roughness":0}"##, "jiggle").as_deref(),
        Some("0")
    );
    assert_eq!(
        value(
            r##"{"id":"a","type":"rectangle","roughness":2.5}"##,
            "jiggle"
        )
        .as_deref(),
        Some("2.5")
    );

    let opacity = |o: &str| {
        value(
            &format!(r##"{{"id":"a","type":"rectangle","opacity":{o}}}"##),
            "opacity",
        )
    };
    assert_eq!(opacity("100"), None);
    assert_eq!(opacity("250"), None);
    assert_eq!(opacity("99").as_deref(), Some("99"));
    assert_eq!(opacity("33.333").as_deref(), Some("33.33"));
    assert_eq!(opacity("0").as_deref(), Some("0"));
    assert_eq!(opacity("-20").as_deref(), Some("0"));

    let rotation = |a: f64| {
        value(
            &format!(r##"{{"id":"a","type":"rectangle","angle":{a}}}"##),
            "rotation",
        )
    };
    let pi = std::f64::consts::PI;
    assert_eq!(rotation(0.0), None);
    assert_eq!(rotation(pi / 2.0).as_deref(), Some("90"));
    assert_eq!(rotation(-pi / 2.0).as_deref(), Some("270"));
    assert_eq!(rotation(pi).as_deref(), Some("180"));
    assert_eq!(rotation(2.0 * pi), None);
    assert_eq!(rotation(-2.0 * pi), None);
    assert_eq!(rotation(5.0 * pi).as_deref(), Some("180"));
    assert_eq!(rotation(1.0).as_deref(), Some("57.3"));
    assert_eq!(rotation(0.00001), None);
    assert_eq!(rotation(-0.00001), None);
    assert_eq!(rotation(0.0001).as_deref(), Some("0.01"));
}

#[test]
fn numbers_are_rounded_to_two_decimals() {
    let r = elements(
        r##"{"id":"a","type":"rectangle","x":0.125,"y":-0.125,"width":10.004,"height":3.3349,
            "strokeWidth":1.005e0}"##,
    );
    let c = cell(&r, "a");
    let g = c.geometry.clone().unwrap();
    assert_eq!((g.x, g.y, g.width, g.height), (0.13, -0.13, 10.0, 3.33));
    let xml = drawio(&r);
    assert!(
        xml.contains(
            r##"<mxGeometry x="0.13" y="-0.13" width="10" height="3.33" as="geometry"/>"##
        ),
        "{xml}"
    );
    // -0.001 rounds to 0, written without a sign.
    let r =
        elements(r##"{"id":"a","type":"rectangle","x":-0.001,"y":-0.004,"width":1,"height":1}"##);
    let xml = drawio(&r);
    assert!(
        xml.contains(r##"<mxGeometry width="1" height="1" as="geometry"/>"##),
        "{xml}"
    );
    assert!(!xml.contains("-0"), "{xml}");
}

#[test]
fn embeds() {
    let r = elements(
        r##"{"id":"a","type":"embeddable","x":1,"y":2,"width":300,"height":200,
            "link":"https://example.com/watch?v=1&t=<2>","backgroundColor":"#ffec99",
            "strokeStyle":"dashed","roughness":2,"opacity":80,"roundness":{"type":3}},
           {"id":"b","type":"iframe","link":5},
           {"id":"c","type":"iframe","link":"relative/path"}"##,
    );
    let a = cell(&r, "a");
    assert_style(
        a,
        "rounded=0;whiteSpace=wrap;html=1;strokeColor=#1e1e1e;fillColor=#ffec99;strokeWidth=2;\
         fillStyle=solid;dashed=1;fixDash=1;dashPattern=8 10;opacity=80",
    );
    assert_eq!(a.label, "https://example.com/watch?v=1&amp;t=&lt;2&gt;");
    assert!(a.metadata.contains(&(
        "link".to_owned(),
        "https://example.com/watch?v=1&t=<2>".to_owned()
    )));
    assert_eq!(cell(&r, "b").label, "");
    // A link that is not a web address is still the label, but no link attribute.
    assert_eq!(cell(&r, "c").label, "relative/path");
    assert_eq!(cell(&r, "c").metadata.len(), 1);
    assert_eq!(r.notes.len(), 3);
    assert!(r
        .notes
        .iter()
        .all(|n| n.ends_with(": embed drawn as a box with its link")));
}

#[test]
fn bound_text_becomes_the_label_of_a_shape() {
    let r = elements(
        r##"{"id":"box","type":"rectangle","x":0,"y":0,"width":200,"height":100},
           {"id":"t","type":"text","x":50,"y":40,"width":100,"height":20,"containerId":"box",
            "text":"wrapped\ntext","originalText":"wrapped text <b> & more","fontSize":16,
            "fontFamily":6,"strokeColor":"#E03131","textAlign":"right","verticalAlign":"top",
            "angle":1,"opacity":10}"##,
    );
    assert_eq!(cells(&r).len(), 1);
    assert!(!has_cell(&r, "t"));
    let c = cell(&r, "box");
    assert_eq!(c.label, "wrapped text &lt;b&gt; &amp; more");
    assert_style(
        c,
        &format!(
            "rounded=0;{BOX};fontSize=16;fontColor=#e03131;fontFamily=Nunito;align=right;verticalAlign=top"
        ),
    );
    assert!(r.notes.is_empty());
}

#[test]
fn bound_text_defaults() {
    for kind in ["rectangle", "stickynote", "ellipse", "diamond"] {
        let r = elements(&format!(
            r##"{{"id":"t","type":"text","containerId":"box","text":"only text"}},
               {{"id":"box","type":"{kind}"}}"##
        ));
        let c = cell(&r, "box");
        assert_eq!(cells(&r).len(), 1, "{kind}");
        // `originalText` defaults to `text`.
        assert_eq!(c.label, "only text");
        let s = style_of(c);
        for key in [
            "fontSize=20",
            "fontColor=#1e1e1e",
            "fontFamily=Excalifont",
            "align=center",
            "verticalAlign=middle",
        ] {
            assert!(s.contains(key), "{kind}: {key}");
        }
    }
}

#[test]
fn bound_text_on_an_arrow() {
    let arrow = r##"{"id":"arr","type":"arrow","points":[[0,0],[100,0]]}"##;
    let text = r##"{"id":"t","type":"text","containerId":"arr","text":"label","textAlign":"left","verticalAlign":"top"}"##;
    let r = elements(&format!("{arrow},{text}"));
    let c = cell(&r, "arr");
    assert_eq!(c.label, "label");
    assert_style(
        c,
        "rounded=0;html=1;strokeColor=#1e1e1e;strokeWidth=2;sketch=1;curveFitting=1;jiggle=1;\
         startArrow=none;startFill=0;endArrow=open;endFill=0;\
         fontSize=20;fontColor=#1e1e1e;fontFamily=Excalifont;labelBackgroundColor=#ffffff",
    );
    // The page background stands behind the label when there is one.
    let r = import(&format!(
        r##"{{"elements":[{arrow},{text}],"appState":{{"viewBackgroundColor":"#FFC"}}}}"##
    ));
    assert_eq!(
        cell(&r, "arr").style.get("labelBackgroundColor"),
        Some("#ffffcc")
    );
    let r = import(&format!(
        r##"{{"elements":[{arrow},{text}],"appState":{{"viewBackgroundColor":"transparent"}}}}"##
    ));
    assert_eq!(
        cell(&r, "arr").style.get("labelBackgroundColor"),
        Some("#ffffff")
    );
}

#[test]
fn which_texts_are_bound() {
    // Only the first text naming a container is its label; the next is a shape.
    let r = elements(
        r##"{"id":"t1","type":"text","containerId":"box","text":"first"},
           {"id":"box","type":"rectangle"},
           {"id":"t2","type":"text","containerId":"box","text":"second"}"##,
    );
    assert_eq!(cell(&r, "box").label, "first");
    assert_eq!(cell(&r, "t2").label, "second");
    assert!(cell(&r, "t2").style.has_token("text"));
    assert_eq!(cells(&r).len(), 2);

    // Containers that take no text, are left out, deleted or missing.
    for container in [
        r##"{"id":"c","type":"line","points":[[0,0],[1,1]]}"##,
        r##"{"id":"c","type":"freedraw","points":[[0,0],[1,1]]}"##,
        r##"{"id":"c","type":"frame"}"##,
        r##"{"id":"c","type":"embeddable"}"##,
        r##"{"id":"c","type":"image","fileId":"none"}"##,
        r##"{"id":"c","type":"text","text":"other"}"##,
        r##"{"id":"c","type":"arrow","points":[]}"##,
        r##"{"id":"c","type":"rectangle","isDeleted":true}"##,
        r##"{"id":"c","type":"mystery"}"##,
        r##"{"id":"other","type":"rectangle"}"##,
    ] {
        let r = elements(&format!(
            r##"{container},{{"id":"t","type":"text","containerId":"c","text":"free"}}"##
        ));
        let t = cell(&r, "t");
        assert!(t.style.has_token("text"), "{container}");
        assert_eq!(t.label, "free");
    }
    // A text naming itself, or with a container id of the wrong type.
    let r = elements(
        r##"{"id":"t","type":"text","containerId":"t","text":"self"},
           {"id":"u","type":"text","containerId":5,"text":"five"}"##,
    );
    assert_eq!(cells(&r).len(), 2);
    // A duplicate of the container's id does not make a second container.
    let r = elements(
        r##"{"id":"box","type":"rectangle"},
           {"id":"box","type":"rectangle"},
           {"id":"t1","type":"text","containerId":"box","text":"a"},
           {"id":"t2","type":"text","containerId":"box","text":"b"}"##,
    );
    assert_eq!(cells(&r).len(), 2);
    assert_eq!(cell(&r, "box").label, "a");
}

#[test]
fn standalone_text() {
    let r = elements(
        r##"{"id":"a","type":"text","x":10,"y":20,"width":80,"height":25,"text":"shown\nas is",
            "originalText":"shown as is","fontSize":28,"fontFamily":3,"strokeColor":"#1971c2",
            "backgroundColor":"#ff0000","strokeWidth":4,"roughness":2,"strokeStyle":"dashed",
            "roundness":{"type":3}}"##,
    );
    let c = cell(&r, "a");
    assert_style(
        c,
        "text;html=1;strokeColor=none;fillColor=none;fontSize=28;fontColor=#1971c2;\
         fontFamily=Cascadia;align=left;verticalAlign=top",
    );
    assert_eq!(c.label, "shown<br>as is");
    assert_eq!(c.kind, ElementKind::Shape);

    // Fixed width: wraps, and shows the original text.
    let r = elements(
        r##"{"id":"a","type":"text","text":"shown\nas is","originalText":"shown as is",
            "autoResize":false,"textAlign":"center","verticalAlign":"bottom","opacity":40,
            "angle":3.141592653589793}"##,
    );
    let c = cell(&r, "a");
    assert_style(
        c,
        "text;html=1;strokeColor=none;fillColor=none;fontSize=20;fontColor=#1e1e1e;\
         fontFamily=Excalifont;align=center;verticalAlign=bottom;opacity=40;rotation=180;\
         whiteSpace=wrap",
    );
    assert_eq!(c.label, "shown as is");

    // `text` and `originalText` stand in for each other; other values of the
    // alignment members take the defaults.
    let r = elements(
        r##"{"id":"a","type":"text","originalText":"orig","textAlign":"justify","verticalAlign":5},
           {"id":"b","type":"text","text":"txt","autoResize":false},
           {"id":"c","type":"text","autoResize":"no","text":5}"##,
    );
    assert_eq!(cell(&r, "a").label, "orig");
    assert_eq!(cell(&r, "a").style.get("align"), Some("left"));
    assert_eq!(cell(&r, "a").style.get("verticalAlign"), Some("top"));
    assert_eq!(cell(&r, "b").label, "txt");
    assert_eq!(cell(&r, "c").label, "");
    assert_eq!(cell(&r, "c").style.get("whiteSpace"), None);
}

#[test]
fn font_families() {
    for (n, name) in [
        ("1", "Virgil"),
        ("2", "Helvetica"),
        ("3", "Cascadia"),
        ("5", "Excalifont"),
        ("6", "Nunito"),
        ("7", "Lilita One"),
        ("8", "Comic Shanns"),
        ("9", "Liberation Sans"),
        ("10", "Assistant"),
        ("4", "Excalifont"),
        ("0", "Excalifont"),
        ("11", "Excalifont"),
        ("\"Virgil\"", "Excalifont"),
        ("null", "Excalifont"),
    ] {
        let got = value(
            &format!(r##"{{"id":"a","type":"text","fontFamily":{n}}}"##),
            "fontFamily",
        );
        assert_eq!(got.as_deref(), Some(name), "{n}");
    }
}

#[test]
fn labels_are_html() {
    let r = elements(
        r##"{"id":"a","type":"text","text":"a<b>&amp;\"q\"\r\nline\rline\nline\ttab\u0000\u001f\u007f\u0085 end"}"##,
    );
    assert_eq!(
        cell(&r, "a").label,
        "a&lt;b&gt;&amp;amp;\"q\"<br>line<br>line<br>linetab end"
    );
    let r = elements(r##"{"id":"a","type":"frame","name":"A & B\n<c>"}"##);
    assert_eq!(cell(&r, "a").label, "A &amp; B<br>&lt;c&gt;");
}

#[test]
fn edge_points() {
    let r = elements(
        r##"{"id":"a","type":"arrow","x":100,"y":200,"width":999,"height":999,
            "points":[[0,0],[50,-20.004],"x",[1],[1,2,3],[null,1],["1","2"],[80,30.126],[120,0]]}"##,
    );
    let c = cell(&r, "a");
    assert_eq!(c.kind, ElementKind::Edge);
    let g = c.geometry.clone().unwrap();
    assert_eq!(g.source_point, Some(Point::new(100.0, 200.0)));
    assert_eq!(g.target_point, Some(Point::new(220.0, 200.0)));
    assert_eq!(
        g.points,
        [Point::new(150.0, 180.0), Point::new(180.0, 230.13)]
    );
    assert!(g.relative);
    assert_eq!((g.x, g.y, g.width, g.height), (0.0, 0.0, 0.0, 0.0));
    assert_eq!(c.style.get("rotation"), None);

    // One point is both ends; two points have no waypoints.
    let r = elements(
        r##"{"id":"a","type":"line","x":5,"y":6,"points":[[1,1]]},
           {"id":"b","type":"line","x":5,"y":6,"points":[[1,1],[2,2]]}"##,
    );
    let g = cell(&r, "a").geometry.clone().unwrap();
    assert_eq!(g.source_point, Some(Point::new(6.0, 7.0)));
    assert_eq!(g.target_point, Some(Point::new(6.0, 7.0)));
    assert!(g.points.is_empty());
    let g = cell(&r, "b").geometry.clone().unwrap();
    assert_eq!(g.target_point, Some(Point::new(7.0, 8.0)));
    assert!(g.points.is_empty());
}

#[test]
fn edges_without_points_are_left_out() {
    let r = elements(
        r##"{"id":"a","type":"arrow"},
           {"id":"b","type":"line","points":[]},
           {"id":"c","type":"freedraw","points":"none"},
           {"id":"d","type":"line","points":[[1],"x",[1,"2"],{}]},
           {"id":"e","type":"line","points":[[1e10,0],[0,-1e10]]}"##,
    );
    assert!(cells(&r).is_empty());
    assert_eq!(
        r.notes,
        [
            "left out a: no points",
            "left out b: no points",
            "left out c: no points",
            "left out d: no points",
            "left out e: no points",
        ]
    );
}

#[test]
fn edge_points_are_turned_about_the_centre_of_their_box() {
    // A quarter turn clockwise about (50, 50): the box of the points, not `width`.
    let r = elements(
        r##"{"id":"a","type":"line","x":0,"y":0,"width":7,"height":7,"angle":1.5707963267948966,
            "points":[[0,0],[100,0],[100,100]]}"##,
    );
    let c = cell(&r, "a");
    let g = c.geometry.clone().unwrap();
    assert_eq!(g.source_point, Some(Point::new(100.0, 0.0)));
    assert_eq!(g.points, [Point::new(100.0, 100.0)]);
    assert_eq!(g.target_point, Some(Point::new(0.0, 100.0)));
    assert_eq!(c.style.get("rotation"), None);
    // Half a turn of one point leaves it where it is.
    let r = elements(
        r##"{"id":"a","type":"line","x":3,"y":4,"angle":3.141592653589793,"points":[[1,1]]}"##,
    );
    let g = cell(&r, "a").geometry.clone().unwrap();
    assert_eq!(g.source_point, Some(Point::new(4.0, 5.0)));
}

#[test]
fn edge_styles() {
    let line =
        "rounded=0;html=1;strokeColor=#1e1e1e;strokeWidth=2;sketch=1;curveFitting=1;jiggle=1";
    let r = elements(
        r##"{"id":"line","type":"line","points":[[0,0],[1,1]]},
           {"id":"arrow","type":"arrow","points":[[0,0],[1,1]]},
           {"id":"free","type":"freedraw","points":[[0,0],[1,1]],"strokeWidth":1,
            "startArrowhead":"arrow","endArrowhead":"arrow","roughness":2},
           {"id":"styled","type":"arrow","points":[[0,0],[1,1]],"strokeColor":"#F00","strokeWidth":4,
            "strokeStyle":"dotted","opacity":25,"roughness":0,"angle":1,
            "backgroundColor":"#00ff00","fillStyle":"hachure",
            "startArrowhead":"dot","endArrowhead":"triangle_outline"}"##,
    );
    assert_style(
        cell(&r, "line"),
        &format!("{line};startArrow=none;startFill=0;endArrow=none;endFill=0"),
    );
    assert_style(
        cell(&r, "arrow"),
        &format!("{line};startArrow=none;startFill=0;endArrow=open;endFill=0"),
    );
    assert_style(
        cell(&r, "free"),
        "rounded=0;html=1;strokeColor=#1e1e1e;strokeWidth=2.5;\
         startArrow=none;startFill=0;endArrow=none;endFill=0",
    );
    assert_style(
        cell(&r, "styled"),
        "rounded=0;html=1;strokeColor=#ff0000;strokeWidth=4;dashed=1;fixDash=1;dashPattern=1.5 10;\
         opacity=25;sketch=1;curveFitting=1;jiggle=0;\
         startArrow=oval;startFill=1;endArrow=block;endFill=0",
    );
    assert!(r.notes.is_empty());
}

#[test]
fn freedraw_width_and_dashes() {
    let r = elements(
        r##"{"id":"a","type":"freedraw","points":[[0,0],[1,1]],"strokeWidth":3,"strokeStyle":"dashed"}"##,
    );
    let c = cell(&r, "a");
    assert_eq!(c.style.get("strokeWidth"), Some("7.5"));
    // The dash pattern is counted from the element's own stroke width.
    assert_eq!(c.style.get("dashPattern"), Some("8 11"));
}

#[test]
fn curved_edges() {
    let curved = |el: &str| value(el, "curved").is_some();
    let three = r##""points":[[0,0],[5,5],[9,0]]"##;
    let two = r##""points":[[0,0],[5,5]]"##;
    let round = r##""roundness":{"type":2}"##;
    assert!(curved(&format!(
        r##"{{"id":"a","type":"freedraw",{three}}}"##
    )));
    assert!(!curved(&format!(
        r##"{{"id":"a","type":"freedraw",{two}}}"##
    )));
    assert!(curved(&format!(
        r##"{{"id":"a","type":"line",{three},{round}}}"##
    )));
    assert!(curved(&format!(
        r##"{{"id":"a","type":"arrow",{three},{round}}}"##
    )));
    assert!(curved(&format!(
        r##"{{"id":"a","type":"arrow",{three},"strokeSharpness":"round"}}"##
    )));
    assert!(curved(&format!(
        r##"{{"id":"a","type":"arrow",{three},{round},"elbowed":false}}"##
    )));
    assert!(curved(&format!(
        r##"{{"id":"a","type":"arrow",{three},{round},"elbowed":"true"}}"##
    )));
    assert!(!curved(&format!(
        r##"{{"id":"a","type":"arrow",{three},{round},"elbowed":true}}"##
    )));
    assert!(!curved(&format!(
        r##"{{"id":"a","type":"arrow",{two},{round}}}"##
    )));
    assert!(!curved(&format!(
        r##"{{"id":"a","type":"arrow",{three}}}"##
    )));
    assert!(!curved(&format!(
        r##"{{"id":"a","type":"line",{three},"roundness":null}}"##
    )));
    // Skipped entries do not count as points.
    assert!(!curved(&format!(
        r##"{{"id":"a","type":"line","points":[[0,0],"x",[5,5]],{round}}}"##
    )));
}

#[test]
fn arrowheads() {
    for (head, marker, fill) in [
        ("null", "none", "0"),
        ("\"arrow\"", "open", "0"),
        ("\"bar\"", "baseDash", "0"),
        ("\"circle\"", "oval", "1"),
        ("\"dot\"", "oval", "1"),
        ("\"circle_outline\"", "oval", "0"),
        ("\"triangle\"", "block", "1"),
        ("\"triangle_outline\"", "block", "0"),
        ("\"diamond\"", "diamond", "1"),
        ("\"diamond_outline\"", "diamond", "0"),
        ("\"cardinality_one\"", "ERone", "0"),
        ("\"crowfoot_one\"", "ERone", "0"),
        ("\"cardinality_many\"", "ERmany", "0"),
        ("\"crowfoot_many\"", "ERmany", "0"),
        ("\"cardinality_one_or_many\"", "ERoneToMany", "0"),
        ("\"crowfoot_one_or_many\"", "ERoneToMany", "0"),
        ("\"cardinality_exactly_one\"", "ERmandOne", "0"),
        ("\"cardinality_zero_or_one\"", "ERzeroToOne", "0"),
        ("\"cardinality_zero_or_many\"", "ERzeroToMany", "0"),
        ("\"something_new\"", "open", "0"),
        ("\"\"", "open", "0"),
        ("\"Arrow\"", "open", "0"),
    ] {
        let r = elements(&format!(
            r##"{{"id":"a","type":"arrow","points":[[0,0],[1,1]],"startArrowhead":{head},"endArrowhead":{head}}}"##
        ));
        let s = &cell(&r, "a").style;
        assert_eq!(s.get("startArrow"), Some(marker), "{head}");
        assert_eq!(s.get("startFill"), Some(fill), "{head}");
        assert_eq!(s.get("endArrow"), Some(marker), "{head}");
        assert_eq!(s.get("endFill"), Some(fill), "{head}");
    }
    // Missing or of the wrong type: no head at the start; at the end `arrow` for an
    // arrow and none for a line. A JSON null is no head.
    let ends = |el: &str| {
        let r = elements(el);
        let s = &cell(&r, "a").style;
        (
            s.get("startArrow").unwrap().to_owned(),
            s.get("endArrow").unwrap().to_owned(),
        )
    };
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    let p = r##""points":[[0,0],[1,1]]"##;
    assert_eq!(
        ends(&format!(r##"{{"id":"a","type":"arrow",{p}}}"##)),
        pair("none", "open")
    );
    assert_eq!(
        ends(&format!(
            r##"{{"id":"a","type":"arrow",{p},"startArrowhead":5,"endArrowhead":5}}"##
        )),
        pair("none", "open")
    );
    assert_eq!(
        ends(&format!(
            r##"{{"id":"a","type":"arrow",{p},"endArrowhead":null}}"##
        )),
        pair("none", "none")
    );
    assert_eq!(
        ends(&format!(r##"{{"id":"a","type":"line",{p}}}"##)),
        pair("none", "none")
    );
    assert_eq!(
        ends(&format!(
            r##"{{"id":"a","type":"line",{p},"startArrowhead":"bar","endArrowhead":"arrow"}}"##
        )),
        pair("baseDash", "open")
    );
    assert_eq!(
        ends(&format!(
            r##"{{"id":"a","type":"line",{p},"endArrowhead":false}}"##
        )),
        pair("none", "none")
    );
}

#[test]
fn bindings() {
    let r = import(
        r##"{"elements":[
        {"id":"a","type":"rectangle","x":0,"y":0,"width":10,"height":10},
        {"id":"arr","type":"arrow","x":10,"y":5,"points":[[0,0],[90,0]],
         "startBinding":{"elementId":"a","focus":0.1,"gap":4,"fixedPoint":[0.5,1]},
         "endBinding":{"elementId":"b"}},
        {"id":"b","type":"ellipse","x":100,"y":0,"width":10,"height":10},
        {"id":"line","type":"line","points":[[0,0],[1,1]],
         "startBinding":{"elementId":"txt"},"endBinding":{"elementId":"img"}},
        {"id":"txt","type":"text","text":"t"},
        {"id":"img","type":"image","fileId":"f"},
        {"id":"toframe","type":"arrow","points":[[0,0],[1,1]],
         "startBinding":{"elementId":"fr"},"endBinding":{"elementId":"emb"}},
        {"id":"fr","type":"frame"},
        {"id":"emb","type":"iframe"}
        ],"files":{"f":{"dataURL":"data:image/png;base64,AA=="}}}"##,
    );
    let id = |x: &str| Some(cell(&r, x).id.clone());
    let arr = cell(&r, "arr");
    assert_eq!(arr.source, id("a"));
    assert_eq!(arr.target, id("b"));
    // The points stay as they are.
    let g = arr.geometry.clone().unwrap();
    assert_eq!(g.source_point, Some(Point::new(10.0, 5.0)));
    assert_eq!(g.target_point, Some(Point::new(100.0, 5.0)));
    // Nothing of where the end was fixed is kept.
    assert!(!arr.style.to_string().contains("exit") && !arr.style.to_string().contains("entry"));
    assert_eq!(cell(&r, "line").source, id("txt"));
    assert_eq!(cell(&r, "line").target, id("img"));
    assert_eq!(cell(&r, "toframe").source, id("fr"));
    assert_eq!(cell(&r, "toframe").target, id("emb"));
}

#[test]
fn bindings_that_are_not_kept() {
    let ends = |others: &str, binding: &str| {
        let r = elements(&format!(
            r##"{others}{{"id":"e","type":"arrow","points":[[0,0],[1,1]],"startBinding":{binding},"endBinding":{binding}}}"##
        ));
        let e = cell(&r, "e");
        (e.source.clone(), e.target.clone())
    };
    let none = (None, None);
    // To an edge, a bound text, a left-out, deleted or missing element, itself, or
    // with a binding of the wrong form.
    assert_eq!(
        ends(
            r##"{"id":"x","type":"line","points":[[0,0],[1,1]]},"##,
            r##"{"elementId":"x"}"##
        ),
        none
    );
    assert_eq!(
        ends(
            r##"{"id":"box","type":"rectangle"},{"id":"x","type":"text","containerId":"box"},"##,
            r##"{"elementId":"x"}"##
        ),
        none
    );
    assert_eq!(
        ends(
            r##"{"id":"x","type":"image","fileId":"none"},"##,
            r##"{"elementId":"x"}"##
        ),
        none
    );
    assert_eq!(
        ends(
            r##"{"id":"x","type":"rectangle","isDeleted":true},"##,
            r##"{"elementId":"x"}"##
        ),
        none
    );
    assert_eq!(
        ends(r##"{"id":"x","type":"blob"},"##, r##"{"elementId":"x"}"##),
        none
    );
    assert_eq!(ends("", r##"{"elementId":"nowhere"}"##), none);
    assert_eq!(ends("", r##"{"elementId":"e"}"##), none);
    assert_eq!(
        ends(
            r##"{"id":"x","type":"rectangle"},"##,
            r##"{"elementId":5}"##
        ),
        none
    );
    assert_eq!(
        ends(r##"{"id":"x","type":"rectangle"},"##, r##""x""##),
        none
    );
    assert_eq!(ends(r##"{"id":"x","type":"rectangle"},"##, "null"), none);
    // A freedraw has no bindings.
    let r = elements(
        r##"{"id":"x","type":"rectangle"},
           {"id":"e","type":"freedraw","points":[[0,0],[1,1]],"startBinding":{"elementId":"x"}}"##,
    );
    assert_eq!(cell(&r, "e").source, None);
}

#[test]
fn a_filled_line_loses_its_fill() {
    let notes = |el: &str| elements(el).notes;
    let note = ["approximated a: fill of a line is not kept"];
    assert_eq!(
        notes(
            r##"{"id":"a","type":"line","points":[[0,0],[5,5],[9,0]],"backgroundColor":"#ffc9c9"}"##
        ),
        note
    );
    for el in [
        r##"{"id":"a","type":"line","points":[[0,0],[5,5]],"backgroundColor":"#ffc9c9"}"##,
        r##"{"id":"a","type":"line","points":[[0,0],[5,5],[9,0]],"backgroundColor":"transparent"}"##,
        r##"{"id":"a","type":"line","points":[[0,0],[5,5],[9,0]]}"##,
        r##"{"id":"a","type":"arrow","points":[[0,0],[5,5],[9,0]],"backgroundColor":"#ffc9c9"}"##,
        r##"{"id":"a","type":"freedraw","points":[[0,0],[5,5],[9,0]],"backgroundColor":"#ffc9c9"}"##,
    ] {
        assert!(notes(el).is_empty(), "{el}");
    }
    let r = elements(
        r##"{"id":"a","type":"line","points":[[0,0],[5,5],[9,0]],"backgroundColor":"#ffc9c9","fillStyle":"solid"}"##,
    );
    let s = cell(&r, "a").style.to_string();
    assert!(!s.contains("fillColor") && !s.contains("fillStyle"), "{s}");
}

#[test]
fn images() {
    let scene = |el: &str, url: &str| {
        import(&format!(
            r##"{{"elements":[{el}],"files":{{"f":{{"mimeType":"image/png","id":"f","dataURL":{url}}}}}}}"##
        ))
    };
    let r = scene(
        r##"{"id":"a","type":"image","x":10,"y":20,"width":64,"height":48,"fileId":"f","status":"saved",
            "strokeColor":"transparent","backgroundColor":"transparent","roughness":1,"strokeWidth":2}"##,
        r##""data:image/png;base64,iVBORw0KGgo+/A==""##,
    );
    let c = cell(&r, "a");
    assert_style(
        c,
        "shape=image;imageAspect=0;image=data:image/png,iVBORw0KGgo+/A==;html=1",
    );
    let g = c.geometry.clone().unwrap();
    assert_eq!((g.x, g.y, g.width, g.height), (10.0, 20.0, 64.0, 48.0));
    assert_eq!(c.label, "");
    assert!(r.notes.is_empty());

    let r = scene(
        r##"{"id":"a","type":"image","fileId":"f","scale":[-1,-1],"opacity":50,"angle":1.5707963267948966,"crop":{"x":1,"y":2}}"##,
        r##""data:image/svg+xml;base64,PHN2Zy8+""##,
    );
    assert_style(
        cell(&r, "a"),
        "shape=image;imageAspect=0;image=data:image/svg+xml,PHN2Zy8+;html=1;flipH=1;flipV=1;\
         opacity=50;rotation=90",
    );
    assert_eq!(r.notes, ["approximated a: image crop is not kept"]);

    for (scale, h, v) in [
        ("[1,1]", false, false),
        ("[-1,1]", true, false),
        ("[1,-0.5]", false, true),
        ("[-1]", true, false),
        ("[\"-1\",null]", false, false),
        ("[0,-0]", false, false),
        ("-1", false, false),
    ] {
        let r = scene(
            &format!(r##"{{"id":"a","type":"image","fileId":"f","scale":{scale},"crop":null}}"##),
            r##""data:image/png;base64,AA==""##,
        );
        let s = &cell(&r, "a").style;
        assert_eq!(s.get("flipH").is_some(), h, "{scale}");
        assert_eq!(s.get("flipV").is_some(), v, "{scale}");
        assert!(r.notes.is_empty());
    }
}

#[test]
fn images_without_usable_data_are_left_out() {
    let left_out = ["left out a: image data missing"];
    let el = r##"{"id":"a","type":"image","fileId":"f"}"##;
    for url in [
        r##""data:image/png;base64,""##,
        r##""data:image/png;base64,AA A=""##,
        r##""data:image/png;base64,AA_-""##,
        r##""data:image/png;base64,AA==\n""##,
        r##""data:image/PNG;base64,AAAA""##,
        r##""data:image/;base64,AAAA""##,
        r##""data:text/html;base64,AAAA""##,
        r##""data:image/png,AAAA""##,
        r##""data:image/png;charset=utf-8;base64,AAAA""##,
        r##""DATA:image/png;base64,AAAA""##,
        r##"" data:image/png;base64,AAAA""##,
        r##""https://example.com/a.png""##,
        r##""""##,
        "5",
        "null",
    ] {
        let r = import(&format!(
            r##"{{"elements":[{el}],"files":{{"f":{{"dataURL":{url}}}}}}}"##
        ));
        assert_eq!(r.notes, left_out, "{url}");
        assert!(cells(&r).is_empty());
    }
    for scene in [
        format!(r##"{{"elements":[{el}]}}"##),
        format!(r##"{{"elements":[{el}],"files":[]}}"##),
        format!(r##"{{"elements":[{el}],"files":{{}}}}"##),
        format!(r##"{{"elements":[{el}],"files":{{"f":"data:image/png;base64,AAAA"}}}}"##),
        format!(r##"{{"elements":[{el}],"files":{{"g":{{"dataURL":"data:image/png;base64,AAAA"}}}}}}"##),
        r##"{"elements":[{"id":"a","type":"image","fileId":5}],"files":{"5":{"dataURL":"data:image/png;base64,AAAA"}}}"##.to_owned(),
        r##"{"elements":[{"id":"a","type":"image"}],"files":{"":{"dataURL":"data:image/png;base64,AAAA"}}}"##.to_owned(),
    ] {
        assert_eq!(import(&scene).notes, left_out, "{scene}");
    }
    // Every mime character the contract allows.
    let r = import(
        r##"{"elements":[{"id":"a","type":"image","fileId":"f"}],
            "files":{"f":{"dataURL":"data:image/vnd.x-1+b.2;base64,QUJD"}}}"##,
    );
    assert_eq!(
        cell(&r, "a").style.get("image"),
        Some("data:image/vnd.x-1+b.2,QUJD")
    );
}

#[test]
fn frames() {
    let r = elements(
        r##"{"id":"f","type":"frame","x":100,"y":100,"width":400,"height":300,"name":"Login <flow>",
            "strokeColor":"#ff0000","backgroundColor":"#00ff00","angle":1,"opacity":20,
            "strokeWidth":9,"roughness":2,"frameId":"other","groupIds":["g"]},
           {"id":"m","type":"magicframe","x":0,"y":0,"width":10,"height":10,"name":null},
           {"id":"other","type":"frame","groupIds":["g"]},
           {"id":"in","type":"rectangle","x":150,"y":120,"width":50,"height":40,"frameId":"f"},
           {"id":"edge","type":"arrow","x":110,"y":110,"points":[[0,0],[20,5],[40,0]],"frameId":"f"}"##,
    );
    let frame = "rounded=0;whiteSpace=wrap;html=1;container=1;collapsible=0;fillColor=none;\
                 strokeColor=#bbbbbb;strokeWidth=2;align=left;verticalAlign=bottom;\
                 labelPosition=center;verticalLabelPosition=top;fontColor=#999999;fontSize=14";
    let f = cell(&r, "f");
    assert_style(f, frame);
    assert_eq!(f.label, "Login &lt;flow&gt;");
    // Its own frame and groups are not read: the parent is the layer.
    assert_eq!(f.parent.as_deref(), Some("1"));
    let g = f.geometry.clone().unwrap();
    assert_eq!((g.x, g.y, g.width, g.height), (100.0, 100.0, 400.0, 300.0));
    assert_style(cell(&r, "m"), frame);
    assert_eq!(cell(&r, "m").label, "");
    assert_eq!(cell(&r, "other").parent.as_deref(), Some("1"));
    // No group cell from two frames in one group.
    assert_eq!(cells(&r).len(), 5);

    // Children are relative to the frame's corner.
    let inside = cell(&r, "in");
    assert_eq!(inside.parent.as_deref(), Some(f.id.as_str()));
    let g = inside.geometry.clone().unwrap();
    assert_eq!((g.x, g.y, g.width, g.height), (50.0, 20.0, 50.0, 40.0));
    let edge = cell(&r, "edge");
    assert_eq!(edge.parent.as_deref(), Some(f.id.as_str()));
    let g = edge.geometry.clone().unwrap();
    assert_eq!(g.source_point, Some(Point::new(10.0, 10.0)));
    assert_eq!(g.points, [Point::new(30.0, 15.0)]);
    assert_eq!(g.target_point, Some(Point::new(50.0, 10.0)));
    assert!(r.notes.is_empty());
}

#[test]
fn a_frame_id_that_names_no_frame() {
    let r = elements(
        r##"{"id":"box","type":"rectangle"},
           {"id":"a","type":"rectangle","x":5,"frameId":"box"},
           {"id":"b","type":"rectangle","x":5,"frameId":"missing"},
           {"id":"c","type":"rectangle","x":5,"frameId":"c"},
           {"id":"d","type":"rectangle","x":5,"frameId":"gone"},
           {"id":"gone","type":"frame","isDeleted":true}"##,
    );
    for c in cells(&r) {
        assert_eq!(c.parent.as_deref(), Some("1"));
    }
}

#[test]
fn a_frame_with_a_negative_size() {
    let r = elements(
        r##"{"id":"f","type":"frame","x":100,"y":100,"width":-40,"height":-30},
           {"id":"a","type":"rectangle","x":70,"y":80,"width":5,"height":5,"frameId":"f"}"##,
    );
    let g = cell(&r, "f").geometry.clone().unwrap();
    assert_eq!((g.x, g.y, g.width, g.height), (60.0, 70.0, 40.0, 30.0));
    let g = cell(&r, "a").geometry.clone().unwrap();
    assert_eq!((g.x, g.y), (10.0, 10.0));
}

#[test]
fn groups() {
    let r = elements(
        r##"{"id":"a","type":"rectangle","x":10,"y":10,"width":50,"height":20,"groupIds":["inner","outer"],"angle":1},
           {"id":"lone","type":"rectangle","x":500,"y":500,"width":5,"height":5,"groupIds":["solo"]},
           {"id":"b","type":"ellipse","x":100,"y":40,"width":-30,"height":60,"groupIds":["outer"]},
           {"id":"c","type":"line","x":0,"y":0,"points":[[5,5],[200,-10],[20,150]],"groupIds":["other","outer"]}"##,
    );
    assert_eq!(cells(&r).len(), 5);
    let group = &cells(&r)[0];
    assert_eq!(group.style.to_string(), "group");
    assert_eq!(group.label, "");
    assert!(!group.connectable);
    assert_eq!(group.kind, ElementKind::Shape);
    assert!(group.metadata.is_empty());
    assert_eq!(group.parent.as_deref(), Some("1"));
    // The smallest box around a (10,10,50,20; its rotation does not count),
    // b (70,40,30,60) and the points of c (5..200, -10..150).
    let g = group.geometry.clone().unwrap();
    assert_eq!((g.x, g.y, g.width, g.height), (5.0, -10.0, 195.0, 160.0));
    for id in ["a", "b", "c"] {
        assert_eq!(
            cell(&r, id).parent.as_deref(),
            Some(group.id.as_str()),
            "{id}"
        );
    }
    let g = cell(&r, "a").geometry.clone().unwrap();
    assert_eq!((g.x, g.y), (5.0, 20.0));
    let g = cell(&r, "b").geometry.clone().unwrap();
    assert_eq!((g.x, g.y, g.width), (65.0, 50.0, 30.0));
    let g = cell(&r, "c").geometry.clone().unwrap();
    assert_eq!(g.source_point, Some(Point::new(0.0, 15.0)));
    assert_eq!(g.points, [Point::new(195.0, 0.0)]);
    assert_eq!(g.target_point, Some(Point::new(15.0, 160.0)));
    // A group of one is not kept.
    assert_eq!(cell(&r, "lone").parent.as_deref(), Some("1"));
    let g = cell(&r, "lone").geometry.clone().unwrap();
    assert_eq!((g.x, g.y), (500.0, 500.0));
}

#[test]
fn what_counts_as_a_group_member() {
    // Bound texts, frames and elements left out do not count: each of these groups
    // has one member that becomes a cell.
    let r = elements(
        r##"{"id":"box","type":"rectangle","groupIds":["g1"]},
           {"id":"label","type":"text","containerId":"box","groupIds":["g1"]},
           {"id":"shape","type":"rectangle","groupIds":["g2"]},
           {"id":"frame","type":"frame","groupIds":["g2"]},
           {"id":"shape3","type":"rectangle","groupIds":["g3"]},
           {"id":"nothing","type":"arrow","points":[],"groupIds":["g3"]},
           {"id":"shape4","type":"rectangle","groupIds":["g4"]},
           {"id":"deleted","type":"rectangle","groupIds":["g4"],"isDeleted":true},
           {"id":"shape5","type":"rectangle","groupIds":[5,"g5",null]},
           {"id":"shape6","type":"rectangle","groupIds":["g5","x",7]}"##,
    );
    assert!(cells(&r).iter().all(|c| c.style.to_string() != "group"));
    assert!(cells(&r).iter().all(|c| c.parent.as_deref() == Some("1")));
    // A standalone text is a member.
    let r = elements(
        r##"{"id":"a","type":"text","text":"a","groupIds":["g"]},
           {"id":"b","type":"image","fileId":"none","groupIds":["g"]},
           {"id":"c","type":"freedraw","points":[[0,0]],"groupIds":["g"]}"##,
    );
    assert_eq!(cells(&r)[0].style.to_string(), "group");
    assert_eq!(cells(&r).len(), 3);
}

#[test]
fn groups_and_frames() {
    let r = elements(
        r##"{"id":"f","type":"frame","x":100,"y":100,"width":300,"height":300},
           {"id":"a","type":"rectangle","x":120,"y":130,"width":10,"height":10,"groupIds":["g"],"frameId":"f"},
           {"id":"b","type":"rectangle","x":150,"y":160,"width":10,"height":10,"groupIds":["g"]},
           {"id":"c","type":"rectangle","x":0,"y":0,"width":10,"height":10,"groupIds":["h"]},
           {"id":"d","type":"rectangle","x":20,"y":20,"width":10,"height":10,"groupIds":["h"],"frameId":"f"},
           {"id":"e","type":"rectangle","x":1,"y":1,"width":1,"height":1,"groupIds":["i"],"frameId":"nope"},
           {"id":"e2","type":"rectangle","x":3,"y":3,"width":1,"height":1,"groupIds":["i"],"frameId":"f"}"##,
    );
    let f = cell(&r, "f");
    // The group of a and b lies in the frame of its first member, a.
    let g = cells(&r)
        .iter()
        .find(|c| c.id == *cell(&r, "a").parent.as_ref().unwrap())
        .unwrap();
    assert_eq!(g.style.to_string(), "group");
    assert_eq!(g.parent.as_deref(), Some(f.id.as_str()));
    let geo = g.geometry.clone().unwrap();
    assert_eq!(
        (geo.x, geo.y, geo.width, geo.height),
        (20.0, 30.0, 40.0, 40.0)
    );
    let geo = cell(&r, "b").geometry.clone().unwrap();
    assert_eq!((geo.x, geo.y), (30.0, 30.0));
    assert_eq!(cell(&r, "b").parent, cell(&r, "a").parent);
    // The group of c and d lies on the layer: its first member has no frame, and a
    // member's own frame does not count.
    let h = cells(&r)
        .iter()
        .find(|c| c.id == *cell(&r, "d").parent.as_ref().unwrap())
        .unwrap();
    assert_eq!(h.style.to_string(), "group");
    assert_eq!(h.parent.as_deref(), Some("1"));
    let i = cells(&r)
        .iter()
        .find(|c| c.id == *cell(&r, "e").parent.as_ref().unwrap())
        .unwrap();
    assert_eq!(i.parent.as_deref(), Some("1"));
}

#[test]
fn order_and_ids() {
    // Scene order: a(0) fr(1) b(2, in group g) c(3, in fr) d(4, in group g)
    // e(5, in fr, group h) t(6, label of a) e2(7, in fr, group h) z(8).
    let r = elements(
        r##"{"id":"a","type":"rectangle"},
           {"id":"fr","type":"frame"},
           {"id":"b","type":"rectangle","groupIds":["g"]},
           {"id":"c","type":"rectangle","frameId":"fr"},
           {"id":"d","type":"rectangle","groupIds":["g"]},
           {"id":"e","type":"rectangle","groupIds":["h"],"frameId":"fr"},
           {"id":"t","type":"text","containerId":"a","text":"label"},
           {"id":"e2","type":"rectangle","groupIds":["h"],"frameId":"fr"},
           {"id":"z","type":"rectangle"}"##,
    );
    let page = &r.document.pages[0];
    let all: Vec<(String, Option<String>, Option<String>)> = page
        .elements()
        .iter()
        .map(|c| {
            (
                c.id.clone(),
                c.parent.clone(),
                excalidraw_id(c).map(str::to_owned),
            )
        })
        .collect();
    let row = |id: &str, parent: Option<&str>, from: Option<&str>| {
        (
            id.to_owned(),
            parent.map(str::to_owned),
            from.map(str::to_owned),
        )
    };
    assert_eq!(
        all,
        [
            row("0", None, None),
            row("1", Some("0"), None),
            row("x1", Some("1"), Some("a")),
            row("x2", Some("1"), Some("fr")),
            row("x3", Some("x2"), Some("c")),
            row("x4", Some("x2"), None),
            row("x5", Some("x4"), Some("e")),
            row("x6", Some("x4"), Some("e2")),
            row("x7", Some("1"), None),
            row("x8", Some("x7"), Some("b")),
            row("x9", Some("x7"), Some("d")),
            row("x10", Some("1"), Some("z")),
        ]
    );
    assert!(page.validate().is_empty());
}

#[test]
fn a_frame_takes_the_place_of_its_first_child() {
    // The frame comes last in the scene but its child c comes first of all.
    let r = elements(
        r##"{"id":"c","type":"rectangle","frameId":"fr"},
           {"id":"a","type":"rectangle"},
           {"id":"m1","type":"rectangle","groupIds":["g"]},
           {"id":"b","type":"rectangle"},
           {"id":"m2","type":"rectangle","groupIds":["g"],"frameId":"fr"},
           {"id":"fr","type":"frame"}"##,
    );
    let order: Vec<_> = cells(&r)
        .iter()
        .map(|c| excalidraw_id(c).unwrap_or("group"))
        .collect();
    assert_eq!(order, ["fr", "c", "a", "group", "m1", "m2", "b"]);
    let ids: Vec<_> = cells(&r).iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["x1", "x2", "x3", "x4", "x5", "x6", "x7"]);
}

#[test]
fn the_written_file() {
    let r = import(
        r##"{"type":"excalidraw","elements":[
        {"id":"box","type":"rectangle","x":10,"y":20,"width":100,"height":50,"seed":99,
         "link":"https://example.com/?a=1&b=\"2\""},
        {"id":"t","type":"text","containerId":"box","text":"A & B\n<C>"},
        {"id":"g1","type":"ellipse","x":0,"y":0,"width":10,"height":10,"groupIds":["g"]},
        {"id":"g2","type":"ellipse","x":20,"y":0,"width":10,"height":10,"groupIds":["g"]},
        {"id":"arrow","type":"arrow","x":0,"y":0,"points":[[0,0],[5,5],[9,0]],
         "startBinding":{"elementId":"box"},"endBinding":{"elementId":"g1"}}
        ],"appState":{"viewBackgroundColor":"#FAFAFA"}}"##,
    );
    let xml = drawio(&r);
    assert!(xml.starts_with(r##"<mxfile><diagram id="excalidraw" name="Page-1"><mxGraphModel background="#fafafa"><root><mxCell id="0"/><mxCell id="1" parent="0"/>"##), "{xml}");
    assert!(xml.contains(
        r##"<object label="A &amp;amp; B&lt;br&gt;&amp;lt;C&amp;gt;" excalidrawId="box" excalidrawSeed="99" link="https://example.com/?a=1&amp;b=&quot;2&quot;" id="x1"><mxCell style=""##
    ), "{xml}");
    assert!(xml.contains(r##"<mxCell id="x2" style="group" vertex="1" connectable="0" parent="1"><mxGeometry width="30" height="10" as="geometry"/></mxCell>"##), "{xml}");
    assert!(xml.contains(r##"edge="1" parent="1" source="x1" target="x3"><mxGeometry relative="1" as="geometry">"##), "{xml}");
    assert!(
        xml.contains(r##"<mxPoint as="sourcePoint"/>"##)
            || xml.contains(r##"<mxPoint x="0" y="0" as="sourcePoint"/>"##),
        "{xml}"
    );
    assert!(
        xml.contains(r##"<Array as="points"><mxPoint x="5" y="5"/></Array>"##),
        "{xml}"
    );
    assert!(
        xml.contains(r##"<mxPoint x="9" as="targetPoint"/>"##)
            || xml.contains(r##"<mxPoint x="9" y="0" as="targetPoint"/>"##),
        "{xml}"
    );

    // It reads back as the same cells and is written again unchanged.
    let back = diagrove_compat_drawio::import_str(&xml).unwrap();
    assert!(back.warnings.is_empty(), "{:?}", back.warnings);
    assert_eq!(
        drawio(&diagrove_excalidraw::Imported {
            document: back.document.clone(),
            notes: Vec::new()
        }),
        xml
    );
    let page = &back.document.pages[0];
    let was = &r.document.pages[0];
    assert_eq!(page.elements().len(), was.elements().len());
    for (a, b) in page.elements().iter().zip(was.elements()) {
        assert_eq!(
            (
                &a.id,
                &a.parent,
                a.kind,
                &a.label,
                a.style.to_string(),
                &a.geometry,
                &a.source,
                &a.target,
                &a.metadata,
                a.connectable
            ),
            (
                &b.id,
                &b.parent,
                b.kind,
                &b.label,
                b.style.to_string(),
                &b.geometry,
                &b.source,
                &b.target,
                &b.metadata,
                b.connectable
            )
        );
    }
}

#[test]
fn characters_the_file_cannot_hold() {
    let r = elements(
        r##"{"id":"a\u0001b\tc￿","type":"rectangle","link":"https://example.com/\u0002x"},
           {"id":"t","type":"text","text":"x\u0003y￾z"}"##,
    );
    let a = &cells(&r)[0];
    assert_eq!(a.metadata[0].1, "a?b?c?");
    assert_eq!(a.metadata[1].1, "https://example.com/?x");
    assert_eq!(cell(&r, "t").label, "xyz");
    let xml = drawio(&r);
    let back = diagrove_compat_drawio::import_str(&xml).unwrap();
    assert_eq!(back.document.pages[0].elements().len(), 4);
    assert_eq!(back.document.pages[0].elements()[2].metadata, a.metadata);
}

#[test]
fn control_characters_in_ids_and_links_are_written_as_question_marks() {
    // Tab and the line breaks too. The ids themselves stay as given for telling
    // elements apart: these two differ only in a control character.
    let r = elements(
        r##"{"id":"nl\n1\ttab","type":"rectangle","link":"https://x.test/a?b\tc?d?"},
           {"id":"nl\r1\ttab","type":"ellipse","link":"mailto:a\r\nb@x.test"},
           {"id":"t","type":"text","containerId":"nl\r1\ttab","text":"label"},
           {"id":"e","type":"arrow","points":[[0,0],[1,1]],"startBinding":{"elementId":"nl\n1\ttab"},
            "endBinding":{"elementId":"nl\r1\ttab"}}"##,
    );
    assert!(r.notes.is_empty(), "{:?}", r.notes);
    let all = cells(&r);
    assert_eq!(all.len(), 3);
    let meta = |n: usize| {
        all[n]
            .metadata
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        meta(0),
        ["excalidrawId=nl?1?tab", "link=https://x.test/a?b?c?d?"]
    );
    assert_eq!(
        meta(1),
        ["excalidrawId=nl?1?tab", "link=mailto:a??b@x.test"]
    );
    assert!(all[0].style.get("rounded").is_some());
    assert!(all[1].style.has_token("ellipse"));
    assert_eq!(all[1].label, "label");
    assert_eq!(all[2].source.as_deref(), Some("x1"));
    assert_eq!(all[2].target.as_deref(), Some("x2"));
}
