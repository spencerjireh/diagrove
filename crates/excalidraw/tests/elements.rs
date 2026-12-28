//! Which elements are read, their defaults and the notes
//! (docs/specs/07-excalidraw.md, "Elements read", "Notes").

mod common;

use common::*;

#[test]
fn elements_without_an_id_are_left_out_with_their_place() {
    let r = elements(
        r##"5, "x", null, [], {"type":"rectangle"}, {"id":7,"type":"rectangle"},
           {"id":null,"isDeleted":true}, {"id":"ok","type":"rectangle"}"##,
    );
    assert_eq!(
        r.notes,
        [
            "left out element 1: no id",
            "left out element 2: no id",
            "left out element 3: no id",
            "left out element 4: no id",
            "left out element 5: no id",
            "left out element 6: no id",
            "left out element 7: no id",
        ]
    );
    assert_eq!(cells(&r).len(), 1);
}

#[test]
fn deleted_elements_are_dropped_without_a_note() {
    let r = elements(
        r##"{"id":"a","type":"rectangle","isDeleted":true},
           {"id":"b","type":"nonsense","isDeleted":true},
           {"id":"c","type":"rectangle","isDeleted":false},
           {"id":"d","type":"rectangle","isDeleted":"true"},
           {"id":"e","type":"rectangle","isDeleted":1}"##,
    );
    assert!(r.notes.is_empty());
    let ids: Vec<_> = cells(&r).iter().filter_map(excalidraw_id).collect();
    assert_eq!(ids, ["c", "d", "e"]);
}

#[test]
fn a_repeated_id_is_left_out() {
    let r = elements(
        r##"{"id":"a","type":"rectangle","isDeleted":true},
           {"id":"a","type":"ellipse"},
           {"id":"a","type":"diamond"},
           {"id":"a","type":"diamond","isDeleted":true},
           {"id":"a","type":"nonsense"},
           {"id":"u","type":"nonsense"},
           {"id":"u","type":"rectangle"}"##,
    );
    // The deleted first one does not use the id; the second does. An element left
    // out for its type still uses its id.
    assert_eq!(
        r.notes,
        [
            "left out a: duplicate id",
            "left out a: duplicate id",
            "left out u: unknown element type nonsense",
            "left out u: duplicate id",
        ]
    );
    assert_eq!(cells(&r).len(), 1);
    assert!(cell(&r, "a").style.has_token("ellipse"));
}

#[test]
fn unknown_types() {
    let long = "t".repeat(50);
    let r = elements(&format!(
        r##"{{"id":"a"}}, {{"id":"b","type":5}}, {{"id":"c","type":null}},
           {{"id":"d","type":"selection"}}, {{"id":"e","type":"{long}"}},
           {{"id":"f","type":""}}, {{"id":"g","type":"Rectangle"}},
           {{"id":"h","type":"two\nlines\ttab"}}, {{"id":"i\n\u0000j","type":"x"}}"##
    ));
    assert_eq!(
        r.notes,
        [
            "left out a: unknown element type ?".to_owned(),
            "left out b: unknown element type ?".to_owned(),
            "left out c: unknown element type ?".to_owned(),
            "left out d: unknown element type selection".to_owned(),
            format!("left out e: unknown element type {}", "t".repeat(40)),
            "left out f: unknown element type ?".to_owned(),
            "left out g: unknown element type Rectangle".to_owned(),
            "left out h: unknown element type two?lines?tab".to_owned(),
            "left out i??j: unknown element type x".to_owned(),
        ]
    );
    assert!(cells(&r).is_empty());
}

#[test]
fn every_known_type_gives_a_cell() {
    let r = import(
        r##"{"elements":[
        {"id":"rectangle","type":"rectangle"}, {"id":"ellipse","type":"ellipse"},
        {"id":"diamond","type":"diamond"}, {"id":"stickynote","type":"stickynote"},
        {"id":"text","type":"text"}, {"id":"line","type":"line","points":[[0,0],[1,1]]},
        {"id":"arrow","type":"arrow","points":[[0,0],[1,1]]},
        {"id":"freedraw","type":"freedraw","points":[[0,0],[1,1]]},
        {"id":"image","type":"image","fileId":"f"}, {"id":"frame","type":"frame"},
        {"id":"magicframe","type":"magicframe"}, {"id":"embeddable","type":"embeddable"},
        {"id":"iframe","type":"iframe"}],
        "files":{"f":{"dataURL":"data:image/png;base64,AA=="}}}"##,
    );
    assert_eq!(cells(&r).len(), 13);
    assert_eq!(
        r.notes,
        [
            "approximated embeddable: embed drawn as a box with its link",
            "approximated iframe: embed drawn as a box with its link",
        ]
    );
}

#[test]
fn defaults_of_a_bare_element() {
    let r = elements(r##"{"id":"a","type":"rectangle"}"##);
    let c = cell(&r, "a");
    assert_style(
        c,
        "rounded=0;whiteSpace=wrap;html=1;strokeColor=#1e1e1e;fillColor=none;strokeWidth=2;\
         sketch=1;curveFitting=1;jiggle=1",
    );
    let g = c.geometry.as_ref().unwrap();
    assert_eq!((g.x, g.y, g.width, g.height), (0.0, 0.0, 0.0, 0.0));
    assert_eq!(c.label, "");
    assert_eq!(c.parent.as_deref(), Some("1"));
    assert_eq!(c.metadata, [("excalidrawId".to_owned(), "a".to_owned())]);
}

#[test]
fn wrong_types_and_huge_numbers_take_the_default() {
    let bare = elements(r##"{"id":"a","type":"rectangle"}"##);
    let r = elements(
        r##"{"id":"a","type":"rectangle","x":"1","y":null,"width":1e10,"height":-1e10,
            "angle":[1],"strokeColor":5,"backgroundColor":null,"fillStyle":7,
            "strokeWidth":"4","strokeStyle":true,"roughness":{},"opacity":"50",
            "roundness":"round","groupIds":"g","frameId":3,"seed":"7","link":9,
            "unknown":{"deep":[1,2,3]}}"##,
    );
    assert_eq!(cells(&r), cells(&bare));
    assert!(r.notes.is_empty());
    // At 1e9 a number is still read.
    let r = elements(r##"{"id":"a","type":"rectangle","x":1e9,"y":-1e9,"width":1e9,"height":1}"##);
    let g = cell(&r, "a").geometry.clone().unwrap();
    assert_eq!((g.x, g.y, g.width, g.height), (1e9, -1e9, 1e9, 1.0));
    // A number too large for a float is a number above 1e9.
    let r = elements(r##"{"id":"a","type":"rectangle","x":1e999,"width":-1e999}"##);
    assert_eq!(cells(&r), cells(&bare));
}

#[test]
fn legacy_stroke_sharpness() {
    let rounded = |el: &str| {
        let r = elements(el);
        cell(&r, "a").style.get("rounded").map(str::to_owned)
    };
    let one = Some("1".to_owned());
    let zero = Some("0".to_owned());
    assert_eq!(
        rounded(
            r##"{"id":"a","type":"rectangle","width":40,"height":80,"strokeSharpness":"round"}"##
        ),
        one
    );
    assert_eq!(
        rounded(r##"{"id":"a","type":"rectangle","strokeSharpness":"sharp"}"##),
        zero
    );
    // A roundness of the wrong type counts as missing; a JSON null is null.
    assert_eq!(
        rounded(r##"{"id":"a","type":"rectangle","roundness":7,"strokeSharpness":"round"}"##),
        one
    );
    assert_eq!(
        rounded(r##"{"id":"a","type":"rectangle","roundness":null,"strokeSharpness":"round"}"##),
        zero
    );
    assert_eq!(
        rounded(r##"{"id":"a","type":"rectangle","roundness":{},"strokeSharpness":"sharp"}"##),
        one
    );
    // The legacy value is type 2: a quarter of the smaller side.
    let r = elements(
        r##"{"id":"a","type":"rectangle","width":400,"height":800,"strokeSharpness":"round"}"##,
    );
    assert_eq!(cell(&r, "a").style.get("arcSize"), Some("200"));
}

#[test]
fn notes_come_in_scene_order_and_in_the_fixed_order_within_an_element() {
    let r = import(
        r##"{"elements":[
        {"id":"img","type":"image","fileId":"f","crop":{"x":0}},
        {"id":"line","type":"line","points":[[0,0],[5,5],[9,0]],"backgroundColor":"#f00","strokeColor":"red"},
        {"id":"gone","type":"image","fileId":"nope","crop":{},"strokeColor":"red"},
        {"id":"ell","type":"ellipse","arc":{"start":0},"backgroundColor":"blue","strokeColor":"green"},
        {"id":"emb","type":"iframe","strokeColor":"x"},
        {"id":"nopoints","type":"arrow","strokeColor":"x","points":[]},
        {"id":"txt","type":"text","containerId":"ell","strokeColor":"hsl(1,2%,3%)"},
        7,
        {"id":"last","type":"freedraw","points":[[0,0]],"strokeColor":"??"}
        ],"files":{"f":{"dataURL":"data:image/png;base64,AA=="}}}"##,
    );
    assert_eq!(
        r.notes,
        [
            "approximated img: image crop is not kept",
            "approximated line: fill of a line is not kept",
            "approximated line: colour not understood",
            "left out gone: image data missing",
            "approximated ell: ellipse arc drawn as a whole ellipse",
            "approximated ell: colour not understood",
            "approximated emb: embed drawn as a box with its link",
            "approximated emb: colour not understood",
            "left out nopoints: no points",
            "approximated txt: colour not understood",
            "left out element 8: no id",
            "approximated last: colour not understood",
        ]
    );
}

#[test]
fn colours_that_are_not_used_give_no_note() {
    let r = import(
        r##"{"elements":[
        {"id":"frame","type":"frame","strokeColor":"red","backgroundColor":"red"},
        {"id":"img","type":"image","fileId":"f","strokeColor":"red","backgroundColor":"red"},
        {"id":"arrow","type":"arrow","points":[[0,0],[1,1],[2,0]],"backgroundColor":"red"},
        {"id":"free","type":"freedraw","points":[[0,0],[1,1],[2,0]],"backgroundColor":"red"},
        {"id":"text","type":"text","backgroundColor":"red"},
        {"id":"num","type":"rectangle","strokeColor":5,"backgroundColor":[]}
        ],"files":{"f":{"dataURL":"data:image/png;base64,AA=="}}}"##,
    );
    assert_eq!(r.notes, Vec::<String>::new());
}

#[test]
fn seed_and_link_attributes() {
    let meta = |el: &str| {
        let r = elements(el);
        cell(&r, "a")
            .metadata
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        meta(
            r##"{"id":"a","type":"rectangle","seed":2147483647,"link":"https://example.com/a?b=1&c=<2>"}"##
        ),
        [
            "excalidrawId=a",
            "excalidrawSeed=2147483647",
            "link=https://example.com/a?b=1&c=<2>"
        ]
    );
    assert_eq!(
        meta(r##"{"id":"a","type":"rectangle","seed":-0,"link":"mailto:a@example.com"}"##),
        [
            "excalidrawId=a",
            "excalidrawSeed=0",
            "link=mailto:a@example.com"
        ]
    );
    assert_eq!(
        meta(r##"{"id":"a","type":"rectangle","seed":-12,"link":"http://x"}"##),
        ["excalidrawId=a", "excalidrawSeed=-12", "link=http://x"]
    );
    for el in [
        r##"{"id":"a","type":"rectangle","seed":1.5,"link":"ftp://x"}"##,
        r##"{"id":"a","type":"rectangle","seed":"12","link":"javascript:alert(1)"}"##,
        r##"{"id":"a","type":"rectangle","seed":null,"link":"HTTPS://x"}"##,
        r##"{"id":"a","type":"rectangle","seed":1e300,"link":" https://x"}"##,
        r##"{"id":"a","type":"rectangle","link":null}"##,
        r##"{"id":"a","type":"rectangle","link":"example.com"}"##,
    ] {
        assert_eq!(meta(el), ["excalidrawId=a"], "{el}");
    }
}

#[test]
fn page_name_and_background() {
    let background = |state: &str| {
        let r = import(&format!(r##"{{"elements":[],"appState":{state}}}"##));
        let page = &r.document.pages[0];
        assert_eq!(page.name, "Page-1");
        assert_eq!(page.root.as_deref(), Some("0"));
        assert_eq!(page.elements()[0].id, "0");
        assert_eq!(page.elements()[1].id, "1");
        assert_eq!(page.elements()[1].parent.as_deref(), Some("0"));
        assert!(r.notes.is_empty());
        page.settings.background.clone()
    };
    assert_eq!(
        background(r##"{"viewBackgroundColor":"#FFF"}"##).as_deref(),
        Some("#ffffff")
    );
    assert_eq!(
        background(r##"{"viewBackgroundColor":"#12AbCd80"}"##).as_deref(),
        Some("#12abcd")
    );
    assert_eq!(
        background(r##"{"viewBackgroundColor":"transparent"}"##),
        None
    );
    assert_eq!(background(r##"{"viewBackgroundColor":"white"}"##), None);
    assert_eq!(background(r##"{"viewBackgroundColor":5}"##), None);
    assert_eq!(background("{}"), None);
    assert_eq!(background("null"), None);
}
