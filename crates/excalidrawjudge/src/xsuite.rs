//! The cases of the export's areas: the hand-written ones of the corpus, the fixed ones
//! written here, and the pages and scenes generated from seeds.

use crate::gen::Rng;
use crate::judge::{Area, Case, Check, Input, Mode};
use crate::xgen::{self, XProfile};
use crate::xjudge::XCheck;
use crate::xmodel::{self, Drawn, Element, Exported, Note, Oversize, Want, XCtx};
use crate::xpage::{self, Geom, XCell, XPage};
use crate::xtrip::Known;
use serde_json::{Map, Value};
use std::path::Path;

/// What the judge's model gives for a page.
pub fn expected(page: &XPage) -> Exported {
    xmodel::export(page, &XCtx::expecting())
}

fn x(a: &'static Area, name: String, file: &str, bytes: Vec<u8>, check: XCheck) -> Case {
    Case {
        area: a,
        name,
        file: file.to_owned(),
        input: Input::Bytes(bytes),
        check: Check::Export(check),
    }
}

fn page_case(a: &'static Area, name: String, page: &XPage, mode: Mode) -> Case {
    x(
        a,
        name,
        "page.drawio",
        xpage::file(std::slice::from_ref(page)).into_bytes(),
        XCheck::Expect {
            want: Box::new(expected(page)),
            page: None,
            mode,
        },
    )
}

fn generated(out: &mut Vec<Case>, a: &'static Area, profile: XProfile, count: usize, base: u64) {
    for seed in 0..count as u64 {
        let page = xgen::page(base + seed, profile);
        // The pictures too are the same bytes twice, and the same with and without -o.
        let mode = match (profile, seed % 4) {
            (XProfile::Drawn, 0) => Mode::Twice,
            (XProfile::Drawn, 1) => Mode::Both,
            _ => Mode::File,
        };
        out.push(page_case(a, format!("gen-{seed:04}"), &page, mode));
    }
}

/// What the round trip to Excalidraw needs to know of a page.
fn known(want: &Exported) -> Known {
    Known {
        drawn: want
            .elements
            .iter()
            .filter(|e| e.drawn.is_some())
            .filter_map(|e| e.text("id").map(str::to_owned))
            .collect(),
        loose: want.loose.clone(),
    }
}

/// Fixed pages of drawn shapes that the corpus cannot hold or that need their own mode.
fn drawn(out: &mut Vec<Case>, a: &'static Area) {
    // A label of more than 100 000 characters: the image or the rectangle (ruling 4).
    for (name, id) in [("long-label-a", "big"), ("long-label-b", "big2")] {
        let mut page = XPage::new("Page-1");
        page.cells.push(vertex(
            id,
            "1",
            "shape=cloud;whiteSpace=wrap",
            &"long label ".repeat(200_000),
            [0.0, 0.0, 120.0, 80.0],
        ));
        let wants = [Oversize::Never, Oversize::LongText]
            .map(|o| xmodel::export(&page, &XCtx::with(o)))
            .to_vec();
        out.push(x(
            a,
            format!("{name}-image-or-rectangle"),
            "page.drawio",
            xpage::file(std::slice::from_ref(&page)).into_bytes(),
            XCheck::ExpectAny {
                wants,
                mode: Mode::File,
            },
        ));
    }
    // Numbers of the style beyond 1000: a picture may need more than 4096 of room, so
    // the image or the rectangle is right (ruling 4). The ids make the stand-in do
    // the one and the other.
    for (i, style) in [
        "shape=cloud;strokeWidth=1e308;fontSize=1e308;opacity=1e308",
        "shape=cloud;strokeWidth=5000",
        "hexagon;spacing=-1000.5;rounded=1",
        "shape=note;fontSize=1001;html=1",
        "shape=cloud;rotation=1e308",
        "triangle;startSize=100000;strokeColor=red",
    ]
    .iter()
    .enumerate()
    {
        for id in ["n", "m"] {
            // A turn of 1e308 degrees is beyond what a float holds exactly.
            let mut page = XPage::new("Page-1");
            page.cells.push(vertex(
                &format!("{id}{i}"),
                "1",
                style,
                "<b>label</b>",
                [5.0, 5.0, 90.0, 50.0],
            ));
            let mut wants = [Oversize::Never, Oversize::LongText]
                .map(|o| xmodel::export(&page, &XCtx::with(o)))
                .to_vec();
            if style.contains("rotation") {
                for w in &mut wants {
                    for e in &mut w.elements {
                        e.members.retain(|(k, _)| k != "angle");
                        if let Some(d) = &mut e.drawn {
                            d.angle = 0.0;
                        }
                    }
                }
            }
            out.push(x(
                a,
                format!("number-beyond-1000-{i}-{id}-image-or-rectangle"),
                "page.drawio",
                xpage::file(std::slice::from_ref(&page)).into_bytes(),
                XCheck::ExpectAny {
                    wants,
                    mode: Mode::File,
                },
            ));
        }
    }
    // Four shapes with an arrow, in every mode.
    let mut page = XPage::new("Page-1");
    for (i, style) in [
        "shape=cloud",
        "shape=hexagon;flipH=1;rotation=30",
        "triangle;flipV=1",
        "shape=note;verticalLabelPosition=bottom;rotation=90",
    ]
    .iter()
    .enumerate()
    {
        page.cells.push(vertex(
            &format!("s{i}"),
            "1",
            style,
            "label",
            [10.0 + 150.0 * i as f64, 20.0, 120.0, 60.0],
        ));
    }
    let mut arrow = edge("e", "1", "", (0.0, 0.0), (0.0, 0.0));
    arrow.source = Some("s0".to_owned());
    arrow.target = Some("s1".to_owned());
    page.cells.push(arrow);
    for mode in [Mode::File, Mode::Stdout, Mode::Both, Mode::Twice] {
        out.push(page_case(
            a,
            format!("four-shapes-{mode:?}").to_lowercase(),
            &page,
            mode,
        ));
    }
    let pages = vec![XPage::new("Empty"), page];
    for (compressed, mode) in [(false, Mode::Twice), (true, Mode::Both)] {
        out.push(x(
            a,
            format!(
                "page-2-{}",
                if compressed { "compressed" } else { "inline" }
            ),
            "pages.drawio",
            xpage::file_with(&pages, compressed).into_bytes(),
            XCheck::Expect {
                want: Box::new(expected(&pages[1])),
                page: Some("2".to_owned()),
                mode,
            },
        ));
    }
}

// The hand-written cases.

pub struct XHand {
    pub name: String,
    pub cites: String,
    pub file: Vec<u8>,
    pub page: Option<String>,
    /// None: the command must fail.
    pub want: Option<Exported>,
}

fn want_of(v: &Value) -> Want {
    if let Some(m) = v.as_object() {
        if m.len() == 1 {
            if let Some(Value::Array(a)) = m.get("$either") {
                return Want::Either(a.clone());
            }
            if let Some(Value::Array(a)) = m.get("$bag") {
                return Want::Bag(a.clone());
            }
            if m.contains_key("$null_or_absent") {
                return Want::NullOrAbsent;
            }
        }
    }
    Want::Is(v.clone())
}

/// A template or an element with what it is `like` filled in.
fn resolve(
    v: &Value,
    templates: &Map<String, Value>,
    depth: usize,
) -> Result<Map<String, Value>, String> {
    let m = v.as_object().ok_or("an element that is not an object")?;
    let mut out = Map::new();
    if let Some(like) = m.get("like").and_then(Value::as_str) {
        if depth > 8 {
            return Err(format!("the template {like} refers to itself"));
        }
        let t = templates
            .get(like)
            .ok_or_else(|| format!("no template {like}"))?;
        out = resolve(t, templates, depth + 1)?;
    }
    for (k, v) in m {
        if k != "like" {
            out.insert(k.clone(), v.clone());
        }
    }
    Ok(out)
}

const SKELETON: (&str, &str) = (
    "<mxfile host=\"hand\"><diagram id=\"p1\" name=\"Page-1\"><mxGraphModel",
    "</root></mxGraphModel></diagram></mxfile>\n",
);

fn hand_case(v: &Value, templates: &Map<String, Value>) -> Result<XHand, String> {
    let text = |key: &str| v.get(key).and_then(Value::as_str);
    let name = text("name").ok_or("a case without name")?.to_owned();
    let file = match (text("file"), text("cells")) {
        (Some(f), _) => f.to_owned(),
        (None, Some(cells)) => {
            let background = text("background").map_or_else(String::new, |b| {
                format!(" background=\"{}\"", xpage::attr(b))
            });
            format!(
                "{}{background}><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>{cells}{}",
                SKELETON.0, SKELETON.1
            )
        }
        (None, None) => return Err(format!("{name}: neither `file` nor `cells`")),
    };
    let mut wanted: Vec<Note> = Vec::new();
    let want = if v.get("fails") == Some(&Value::Bool(true)) {
        None
    } else {
        let mut elements = Vec::new();
        for e in v
            .get("elements")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("{name}: no elements"))?
        {
            let m = resolve(e, templates, 0).map_err(|e| format!("{name}: {e}"))?;
            for must in ["id", "type", "seed"] {
                if !m.contains_key(must) {
                    return Err(format!("{name}: an element without `{must}`"));
                }
            }
            // A drawn shape: `cell` is the cell's box, which the element's box contains.
            let drawn = match m.get("cell") {
                None => None,
                Some(c) => {
                    let b: Vec<f64> = c
                        .as_array()
                        .map(|a| a.iter().filter_map(Value::as_f64).collect())
                        .unwrap_or_default();
                    let [bx, by, bw, bh] = b[..] else {
                        return Err(format!("{name}: `cell` is not four numbers"));
                    };
                    for must in ["x", "y", "width", "height"] {
                        if m.contains_key(must) {
                            return Err(format!("{name}: a drawn shape with `{must}`"));
                        }
                    }
                    Some(Drawn {
                        cell: [bx, by, bw, bh],
                        angle: m.get("angle").and_then(Value::as_f64).unwrap_or(0.0),
                        svg: String::new(),
                    })
                }
            };
            elements.push(Element {
                cell: m
                    .get("from")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                members: m
                    .iter()
                    .filter(|(k, _)| *k != "from" && *k != "cell")
                    .map(|(k, v)| (k.clone(), want_of(v)))
                    .collect(),
                drawn,
            });
        }
        let files = v
            .get("files")
            .and_then(Value::as_object)
            .map(|f| f.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default();
        // A note is a text, or `{"maybe": <text>}` for a line that may be missing.
        if let Some(Value::Array(a)) = v.get("notes") {
            for n in a {
                let (line, optional) = match (n.as_str(), n.get("maybe").and_then(Value::as_str)) {
                    (Some(l), _) => (l, false),
                    (None, Some(l)) => (l, true),
                    _ => return Err(format!("{name}: a note that is not text")),
                };
                wanted.push(Note {
                    line: line.to_owned(),
                    optional,
                });
            }
        }
        let notes = wanted
            .iter()
            .filter(|n| !n.optional)
            .map(|n| n.line.clone())
            .collect();
        Some(Exported {
            background: text("view").unwrap_or("#ffffff").to_owned(),
            elements,
            files,
            notes,
            wanted,
            loose: Vec::new(),
            doubtful: 0,
            fragile: false,
        })
    };
    Ok(XHand {
        name,
        cites: text("cites").unwrap_or_default().to_owned(),
        file: file.into_bytes(),
        page: text("page").map(str::to_owned),
        want,
    })
}

/// The hand-written cases of one area (`export/<area>.json`); none without a file.
pub fn hand(corpus: &Path, area: &str) -> Result<Vec<XHand>, String> {
    let dir = corpus.join("export");
    let path = dir.join(format!("{area}.json"));
    if !path.exists() {
        return Ok(Vec::new());
    }
    let read = |p: &Path| -> Result<Value, String> {
        let body = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
        serde_json::from_str(&body).map_err(|e| format!("{}: {e}", p.display()))
    };
    let templates = read(&dir.join("templates.json"))?;
    let templates = templates
        .as_object()
        .ok_or("templates.json is not an object")?;
    read(&path)?
        .as_array()
        .ok_or_else(|| format!("{}: not an array", path.display()))?
        .iter()
        .map(|c| hand_case(c, templates))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("{}: {e}", path.display()))
}

// Fixed pages.

fn vertex(id: &str, parent: &str, style: &str, label: &str, b: [f64; 4]) -> XCell {
    XCell {
        id: id.to_owned(),
        parent: Some(parent.to_owned()),
        label: label.to_owned(),
        style: style.to_owned(),
        vertex: true,
        visible: true,
        geom: Some(Geom {
            x: b[0],
            y: b[1],
            w: b[2],
            h: b[3],
            ..Geom::default()
        }),
        ..XCell::default()
    }
}

fn edge(id: &str, parent: &str, style: &str, from: (f64, f64), to: (f64, f64)) -> XCell {
    XCell {
        id: id.to_owned(),
        parent: Some(parent.to_owned()),
        style: style.to_owned(),
        edge: true,
        visible: true,
        geom: Some(Geom {
            relative: true,
            source_point: Some(from),
            target_point: Some(to),
            ..Geom::default()
        }),
        ..XCell::default()
    }
}

/// Three pages that differ, with and without notes.
fn three_pages() -> Vec<XPage> {
    let mut one = XPage::new("First");
    one.cells.push(vertex(
        "a",
        "1",
        "rounded=1;html=1",
        "one",
        [10.0, 20.0, 120.0, 60.0],
    ));
    one.cells.push(edge("e", "1", "", (0.0, 0.0), (50.0, 50.0)));
    let mut two = XPage::new("Second");
    two.background = Some("#EEF".to_owned());
    two.cells.push(vertex(
        "b",
        "1",
        "shape=hexagon",
        "",
        [0.0, 0.0, 40.0, 40.0],
    ));
    two.cells
        .push(vertex("t", "1", "text;html=1", "", [0.0, 50.0, 40.0, 20.0]));
    two.cells.push(vertex(
        "c",
        "1",
        "ellipse;strokeColor=red",
        "<b>x</b>",
        [60.0, 0.0, 40.0, 40.0],
    ));
    let mut three = XPage::new("Third");
    three.cells.clear();
    three.cells.push(XCell {
        id: "root".into(),
        visible: true,
        ..XCell::default()
    });
    three.cells.push(XCell {
        id: "layer".into(),
        parent: Some("root".into()),
        visible: true,
        ..XCell::default()
    });
    three
        .cells
        .push(vertex("d", "layer", "rhombus", "", [5.0, 5.0, 30.0, 30.0]));
    vec![one, two, three]
}

fn command(out: &mut Vec<Case>, a: &'static Area, n: usize) {
    let pages = three_pages();
    let file = xpage::file(&pages).into_bytes();
    let packed = xpage::file_with(&pages, true).into_bytes();
    let expect = |name: &str, bytes: &[u8], at: usize, arg: Option<&str>, mode: Mode| {
        x(
            a,
            name.to_owned(),
            "pages.drawio",
            bytes.to_vec(),
            XCheck::Expect {
                want: Box::new(expected(&pages[at])),
                page: arg.map(str::to_owned),
                mode,
            },
        )
    };
    for (name, at, arg, mode) in [
        ("default-page-is-1-file", 0, None, Mode::File),
        ("default-page-is-1-stdout", 0, None, Mode::Stdout),
        ("default-page-both", 0, None, Mode::Both),
        ("default-page-twice", 0, None, Mode::Twice),
        ("page-1-file", 0, Some("1"), Mode::File),
        ("page-1-both", 0, Some("1"), Mode::Both),
        ("page-2-notes-exit-0-file", 1, Some("2"), Mode::File),
        ("page-2-notes-exit-0-stdout", 1, Some("2"), Mode::Stdout),
        ("page-2-notes-exit-0-both", 1, Some("2"), Mode::Both),
        ("page-2-notes-exit-0-twice", 1, Some("2"), Mode::Twice),
        ("page-3-file", 2, Some("3"), Mode::File),
        ("page-3-both", 2, Some("3"), Mode::Both),
    ] {
        out.push(expect(name, &file, at, arg, mode));
    }
    for (name, at, arg, mode) in [
        ("compressed-default-page", 0, None, Mode::File),
        ("compressed-page-2", 1, Some("2"), Mode::Both),
        ("compressed-page-3", 2, Some("3"), Mode::Twice),
    ] {
        out.push(expect(name, &packed, at, arg, mode));
    }
    let fails = |name: String, bytes: Option<Vec<u8>>, arg: Option<&str>, with_o: bool| Case {
        area: a,
        name,
        file: if bytes.is_some() {
            "pages.drawio".to_owned()
        } else {
            "not-there.drawio".to_owned()
        },
        input: match bytes {
            Some(b) => Input::Bytes(b),
            None => Input::Missing,
        },
        check: Check::Export(XCheck::Fails {
            page: arg.map(str::to_owned),
            with_o,
        }),
    };
    for with_o in [true, false] {
        let tag = if with_o { "with-o" } else { "stdout" };
        for (name, arg) in [
            ("page-0", "0"),
            ("page-4-of-3", "4"),
            ("page-100", "100"),
            ("page-65536", "65536"),
        ] {
            out.push(fails(
                format!("fails-{name}-{tag}"),
                Some(file.clone()),
                Some(arg),
                with_o,
            ));
        }
        out.push(fails(
            format!("fails-compressed-page-4-{tag}"),
            Some(packed.clone()),
            Some("4"),
            with_o,
        ));
        let cut = file.len() / 2;
        let bad: [(&str, Vec<u8>); 6] = [
            ("empty", Vec::new()),
            ("words", b"this is not a diagram\n".to_vec()),
            ("cut-off", file[..cut].to_vec()),
            ("binary", vec![0xff, 0xfe, 0x00, 0x01, 0x80]),
            (
                "json",
                b"{\"type\": \"excalidraw\", \"elements\": []}".to_vec(),
            ),
            ("unclosed", b"<mxfile><diagram>".to_vec()),
        ];
        for (name, bytes) in bad {
            out.push(fails(
                format!("fails-{name}-{tag}"),
                Some(bytes.clone()),
                None,
                with_o,
            ));
            out.push(fails(
                format!("fails-{name}-page-1-{tag}"),
                Some(bytes),
                Some("1"),
                with_o,
            ));
        }
        out.push(fails(
            format!("fails-missing-input-{tag}"),
            None,
            None,
            with_o,
        ));
        out.push(fails(
            format!("fails-missing-input-page-2-{tag}"),
            None,
            Some("2"),
            with_o,
        ));
    }
    // Generated files of two or three pages, one of them asked for.
    for seed in 0..n as u64 {
        let mut rng = Rng::new(9000 + seed);
        let count = 1 + rng.below(3);
        let pages: Vec<XPage> = (0..count)
            .map(|i| {
                let mut p = xgen::page(
                    9000 + seed * 7 + i as u64,
                    if i % 2 == 0 {
                        XProfile::Mixed
                    } else {
                        XProfile::Notes
                    },
                );
                p.name = format!("Page-{}", i + 1);
                p
            })
            .collect();
        let at = rng.below(count);
        let mode = [Mode::Both, Mode::Twice, Mode::Stdout, Mode::File][(seed % 4) as usize];
        let arg = if at == 0 && rng.chance(50) {
            None
        } else {
            Some((at + 1).to_string())
        };
        out.push(x(
            a,
            format!("gen-{seed:04}-page-{}-of-{count}-{mode:?}", at + 1).to_lowercase(),
            "pages.drawio",
            xpage::file_with(&pages, seed % 5 == 4).into_bytes(),
            XCheck::Expect {
                want: Box::new(expected(&pages[at])),
                page: arg,
                mode,
            },
        ));
    }
}

fn holds(out: &mut Vec<Case>, a: &'static Area, n: usize) {
    for seed in 0..n as u64 {
        let page = xgen::page(31_000 + seed, XProfile::Clean);
        out.push(x(
            a,
            format!("gen-{seed:04}"),
            "page.drawio",
            xpage::file(std::slice::from_ref(&page)).into_bytes(),
            XCheck::Holds(Box::new(page)),
        ));
    }
}

fn trips(out: &mut Vec<Case>, a: &'static Area, n: usize) {
    match a.key {
        "trip-scene" => {
            for seed in 0..n as u64 {
                let scene = xgen::trip_scene(seed);
                out.push(x(
                    a,
                    format!("gen-{seed:04}"),
                    "scene.excalidraw",
                    serde_json::to_vec(&scene).unwrap_or_default(),
                    XCheck::TripScene(Box::new(scene)),
                ));
            }
        }
        "trip-page" => {
            for seed in 0..n as u64 {
                let page = xgen::page(52_000 + seed, XProfile::Clean);
                let want = expected(&page);
                out.push(x(
                    a,
                    format!("gen-{seed:04}"),
                    "page.drawio",
                    xpage::file(std::slice::from_ref(&page)).into_bytes(),
                    XCheck::TripPage {
                        least: want.elements.len(),
                        known: known(&want),
                    },
                ));
            }
        }
        "trip-drawn" => {
            for seed in 0..n as u64 {
                let page = xgen::page(93_000 + seed, XProfile::DrawnClean);
                let want = expected(&page);
                let bytes = xpage::file(std::slice::from_ref(&page)).into_bytes();
                // Two pages in three go round; the third is read back by the import.
                let check = if seed % 3 == 2 {
                    XCheck::Refs {
                        scene: false,
                        least: want.elements.len(),
                    }
                } else {
                    XCheck::TripPage {
                        least: want.elements.len(),
                        known: known(&want),
                    }
                };
                let tag = if seed % 3 == 2 { "reads-back" } else { "round" };
                out.push(x(
                    a,
                    format!("gen-{seed:04}-{tag}"),
                    "page.drawio",
                    bytes,
                    check,
                ));
            }
        }
        _ => {
            for seed in 0..n as u64 {
                if seed % 3 == 0 {
                    let scene = xgen::trip_scene(70_000 + seed);
                    out.push(x(
                        a,
                        format!("gen-{seed:04}-scene"),
                        "scene.excalidraw",
                        serde_json::to_vec(&scene).unwrap_or_default(),
                        XCheck::Refs {
                            scene: true,
                            least: scene["elements"].as_array().map_or(0, Vec::len),
                        },
                    ));
                } else {
                    let profile = [
                        XProfile::Mixed,
                        XProfile::Order,
                        XProfile::Edges,
                        XProfile::Images,
                    ][(seed % 4) as usize];
                    let page = xgen::page(70_000 + seed, profile);
                    out.push(x(
                        a,
                        format!("gen-{seed:04}-page"),
                        "page.drawio",
                        xpage::file(std::slice::from_ref(&page)).into_bytes(),
                        XCheck::Refs {
                            scene: false,
                            least: expected(&page).elements.len(),
                        },
                    ));
                }
            }
        }
    }
}

// Hostile input.

fn robust_case(out: &mut Vec<Case>, a: &'static Area, name: String, bytes: Vec<u8>) {
    out.push(x(
        a,
        name,
        "hostile.drawio",
        bytes,
        XCheck::Robust { page: None },
    ));
}

fn lazy(
    out: &mut Vec<Case>,
    a: &'static Area,
    name: &str,
    make: impl Fn() -> Vec<u8> + Send + Sync + 'static,
) {
    out.push(Case {
        area: a,
        name: name.to_owned(),
        file: "hostile.drawio".to_owned(),
        input: Input::Make(Box::new(make)),
        check: Check::Export(XCheck::Robust { page: None }),
    });
}

fn wrap_cells(cells: &str) -> Vec<u8> {
    format!(
        "{}><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>{cells}{}",
        SKELETON.0, SKELETON.1
    )
    .into_bytes()
}

const WILD_STYLES: [&str; 26] = [
    "",
    ";;;;",
    "=",
    "=;=;=",
    "shape=",
    "shape=image;image=",
    "shape=image;image=data:image/png;base64,AAAA",
    "image;image=data:,",
    "text;html=1",
    "group",
    "group;container=1;text;ellipse;rhombus;image",
    "container=1;rotation=NaN",
    "rotation=1e999;opacity=1e999;strokeWidth=1e999;fontSize=1e999",
    "rotation=-1e308;opacity=-0;strokeWidth=-0;fontSize=0.0000001",
    "strokeColor=#;fillColor=#fffffffffffffffffffffffffffffffff;fontColor=\u{1f600}",
    "dashed=1;dashPattern=",
    "dashed=1;dashPattern=        ",
    "sketch=1;jiggle=inf",
    "sketch=1;jiggle=NaN",
    "startArrow=;endArrow=;startFill=;endFill=",
    "startArrow=\u{7f}\u{80};endArrow=none;edgeStyle=",
    "curved=1;edgeStyle=orthogonalEdgeStyle;entryX=NaN",
    "fontFamily=;fontSize=;align=;verticalAlign=",
    "whiteSpace=wrap;whiteSpace=wrap;whiteSpace=nowrap",
    "ellipse;ellipse;ellipse=1;shape=ellipse;shape=rhombus",
    "a=b=c=d;e;f=;=g",
];
const WILD_LABELS: [&str; 22] = [
    "",
    "<",
    ">",
    "<<<<",
    "<br",
    "<div",
    "</",
    "<b><i><u>",
    "</b></i></u>",
    "<style>",
    "<script>never closed",
    "<style></style></style>",
    "&",
    "&#;",
    "&#x;",
    "&#x110000;",
    "&#xD800;",
    "&#99999999999999999999;",
    "&#0;&#1;&#127;&#128;",
    "<!-- comment -->",
    "<BR><DIV>upper</DIV>",
    "\u{feff}\u{200b}\u{202e}\u{1f600}\u{301}",
];
const WILD_NUMBERS: [&str; 16] = [
    "0",
    "-0",
    "1e308",
    "-1e308",
    "1e999",
    "NaN",
    "Infinity",
    "-Infinity",
    "",
    " ",
    "abc",
    "0x10",
    "1,5",
    "9007199254740993",
    "0.0000000000001",
    "1e-320",
];

fn wild_page(seed: u64) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    let count = 1 + rng.below(14);
    let ids: Vec<String> = (0..count)
        .map(|i| match rng.below(12) {
            0 => "0".to_owned(),
            1 => "1".to_owned(),
            2 => String::new(),
            3 => format!("dup{}", rng.below(2)),
            _ => format!("w{i}"),
        })
        .collect();
    let mut cells = String::new();
    for id in &ids {
        let other = |rng: &mut Rng| match rng.below(8) {
            0 => "nowhere".to_owned(),
            1 => "0".to_owned(),
            2 => id.clone(),
            3 | 4 => "1".to_owned(),
            _ => rng.pick(&ids).clone(),
        };
        let parent = other(&mut rng);
        let kind = match rng.below(8) {
            0 => "",
            1 => " vertex=\"1\" edge=\"1\"",
            2 | 3 => " edge=\"1\"",
            _ => " vertex=\"1\"",
        };
        let mut attrs = format!(
            " id=\"{}\" value=\"{}\" style=\"{}\"{kind} parent=\"{}\"",
            xpage::attr(id),
            xpage::attr(rng.pick(&WILD_LABELS)),
            xpage::attr(rng.pick(&WILD_STYLES)),
            xpage::attr(&parent)
        );
        if rng.chance(40) {
            attrs.push_str(&format!(" source=\"{}\"", xpage::attr(&other(&mut rng))));
        }
        if rng.chance(40) {
            attrs.push_str(&format!(" target=\"{}\"", xpage::attr(&other(&mut rng))));
        }
        if rng.chance(15) {
            attrs.push_str(" visible=\"0\"");
        }
        let num = |rng: &mut Rng| xpage::attr(rng.pick(&WILD_NUMBERS));
        let geometry = match rng.below(6) {
            0 => String::new(),
            1 => "<mxGeometry/>".to_owned(),
            2 => "<mxGeometry as=\"geometry\"><mxPoint as=\"sourcePoint\"/><Array as=\"points\"><mxPoint/><mxGeometry/></Array></mxGeometry>".to_owned(),
            3 => format!(
                "<mxGeometry relative=\"1\" as=\"geometry\"><mxPoint x=\"{}\" y=\"{}\" as=\"sourcePoint\"/><mxPoint x=\"{}\" y=\"{}\" as=\"targetPoint\"/><Array as=\"points\"><mxPoint x=\"{}\" y=\"{}\"/></Array></mxGeometry>",
                num(&mut rng), num(&mut rng), num(&mut rng), num(&mut rng), num(&mut rng), num(&mut rng)
            ),
            _ => format!(
                "<mxGeometry x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" as=\"geometry\"/>",
                num(&mut rng), num(&mut rng), num(&mut rng), num(&mut rng)
            ),
        };
        match rng.below(6) {
            0 => cells.push_str(&format!(
                "<object label=\"{}\" excalidrawId=\"{}\" excalidrawSeed=\"{}\" link=\"{}\" id=\"{}\"><mxCell style=\"{}\"{kind} parent=\"{}\">{geometry}</mxCell></object>",
                xpage::attr(rng.pick(&WILD_LABELS)),
                xpage::attr(rng.pick(&ids)),
                num(&mut rng),
                xpage::attr(rng.pick(&WILD_LABELS)),
                xpage::attr(id),
                xpage::attr(rng.pick(&WILD_STYLES)),
                xpage::attr(&parent)
            )),
            1 => cells.push_str("<object id=\"lonely\"/><UserObject/><mxCell/><something else=\"1\"/>"),
            _ => cells.push_str(&format!("<mxCell{attrs}>{geometry}</mxCell>")),
        }
    }
    wrap_cells(&cells)
}

fn robust(out: &mut Vec<Case>, a: &'static Area, quick: bool) {
    let per = if quick { 5 } else { 40 };
    // Valid files cut, flipped and with bytes put in.
    let mut rng = Rng::new(4242);
    for seed in 0..3u64 {
        let pages = [
            xgen::page(600 + seed, XProfile::Mixed),
            xgen::page(700 + seed, XProfile::Notes),
        ];
        let plain = xpage::file(&pages).into_bytes();
        let packed = xpage::file_with(&pages, true).into_bytes();
        for (form, bytes) in [("inline", &plain), ("compressed", &packed)] {
            for i in 0..per {
                let cut = bytes.len() * (i + 1) / (per + 1);
                robust_case(
                    out,
                    a,
                    format!("cut-{form}-{seed}-{i:03}"),
                    bytes[..cut].to_vec(),
                );
                let mut flipped = bytes.clone();
                for _ in 0..1 + rng.below(3) {
                    let at = rng.below(flipped.len());
                    flipped[at] ^= 1 << rng.below(8);
                }
                robust_case(out, a, format!("flipped-{form}-{seed}-{i:03}"), flipped);
                let mut put = bytes.clone();
                let at = rng.below(put.len());
                let what: &[u8] = [
                    &b"<"[..],
                    b">",
                    b"\"",
                    b"&",
                    b"\0",
                    b"]]>",
                    b"<!--",
                    b"<mxCell id=\"0\"/>",
                    b"&#0;",
                    b"\xff",
                ][rng.below(10)];
                put.splice(at..at, what.iter().copied());
                robust_case(out, a, format!("put-{form}-{seed}-{i:03}"), put);
            }
        }
    }
    for i in 0..per * 3 {
        let len = rng.below(300);
        let bytes: Vec<u8> = (0..len).map(|_| rng.below(256) as u8).collect();
        robust_case(out, a, format!("random-bytes-{i:03}"), bytes);
    }
    for i in 0..(per * 12) as u64 {
        robust_case(out, a, format!("wild-{i:04}"), wild_page(88_000 + i));
    }
    // Structures a page should not have.
    let fixed: Vec<(&str, String)> = vec![
        ("no-root-cell", "<mxCell id=\"a\" vertex=\"1\" parent=\"1\"/>".into()),
        ("self-parent", "<mxCell id=\"a\" vertex=\"1\" parent=\"a\"><mxGeometry width=\"10\" height=\"10\" as=\"geometry\"/></mxCell>".into()),
        ("parent-cycle", "<mxCell id=\"a\" vertex=\"1\" parent=\"b\"/><mxCell id=\"b\" vertex=\"1\" parent=\"c\"/><mxCell id=\"c\" vertex=\"1\" parent=\"a\"/><mxCell id=\"e\" edge=\"1\" parent=\"1\" source=\"a\" target=\"b\"/>".into()),
        ("layer-under-cell", "<mxCell id=\"a\" vertex=\"1\" parent=\"1\"/><mxCell id=\"0\" parent=\"a\"/><mxCell id=\"1\" parent=\"a\"/>".into()),
        ("duplicate-ids", "<mxCell id=\"a\" value=\"x\" vertex=\"1\" parent=\"1\"><mxGeometry width=\"10\" height=\"10\" as=\"geometry\"/></mxCell><mxCell id=\"a\" value=\"y\" vertex=\"1\" parent=\"1\"><mxGeometry width=\"10\" height=\"10\" as=\"geometry\"/></mxCell><mxCell id=\"a\" edge=\"1\" parent=\"1\" source=\"a\" target=\"a\"/><mxCell id=\"a-label\" value=\"z\" vertex=\"1\" parent=\"1\"/><mxCell id=\"a-2\" vertex=\"1\" parent=\"1\"/>".into()),
        ("edge-to-itself", "<mxCell id=\"e\" edge=\"1\" parent=\"1\" source=\"e\" target=\"e\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>".into()),
        ("edges-to-edges", "<mxCell id=\"e\" edge=\"1\" parent=\"1\" source=\"f\" target=\"f\"/><mxCell id=\"f\" edge=\"1\" parent=\"e\" source=\"e\" target=\"e\"/><mxCell id=\"g\" value=\"l\" vertex=\"1\" parent=\"f\"/><mxCell id=\"h\" edge=\"1\" parent=\"g\" source=\"g\" target=\"1\"/>".into()),
        ("edge-under-edge-label", "<mxCell id=\"e\" edge=\"1\" parent=\"1\"><mxGeometry relative=\"1\" as=\"geometry\"><mxPoint as=\"sourcePoint\"/><mxPoint x=\"10\" as=\"targetPoint\"/></mxGeometry></mxCell><mxCell id=\"l\" value=\"l\" vertex=\"1\" parent=\"e\"/><mxCell id=\"k\" value=\"k\" vertex=\"1\" parent=\"l\"/><mxCell id=\"m\" edge=\"1\" parent=\"1\" source=\"l\" target=\"k\"/>".into()),
        ("frame-in-frame", "<mxCell id=\"f\" style=\"container=1\" vertex=\"1\" parent=\"1\"/><mxCell id=\"g\" style=\"container=1\" vertex=\"1\" parent=\"f\"/><mxCell id=\"h\" style=\"container=1;group\" vertex=\"1\" parent=\"g\"/><mxCell id=\"i\" style=\"text\" value=\"t\" vertex=\"1\" parent=\"h\"/><mxCell id=\"e\" edge=\"1\" parent=\"h\" source=\"f\" target=\"g\"/>".into()),
        ("ids-that-clash", "<object label=\"a\" excalidrawId=\"x\" id=\"c1\"><mxCell vertex=\"1\" parent=\"1\"/></object><object label=\"b\" excalidrawId=\"x\" id=\"c2\"><mxCell vertex=\"1\" parent=\"1\"/></object><object label=\"c\" excalidrawId=\"x-label\" id=\"c3\"><mxCell vertex=\"1\" parent=\"1\"/></object><object label=\"d\" excalidrawId=\"x-2\" id=\"c4\"><mxCell vertex=\"1\" parent=\"1\"/></object><object label=\"e\" excalidrawId=\"x-label-2\" id=\"x-2-label\"><mxCell vertex=\"1\" parent=\"1\"/></object>".into()),
        ("image-clashes", "<object label=\"\" excalidrawId=\"i\" id=\"c1\"><mxCell style=\"shape=image;image=data:image/png,AAAA\" vertex=\"1\" parent=\"1\"/></object><object label=\"\" excalidrawId=\"i\" id=\"c2\"><mxCell style=\"shape=image;image=data:image/png,BBBB\" vertex=\"1\" parent=\"1\"/></object>".into()),
        ("empty-ids", "<mxCell id=\"\" value=\"x\" vertex=\"1\" parent=\"1\"/><object label=\"y\" excalidrawId=\"\" id=\"\"><mxCell vertex=\"1\" parent=\"1\"/></object><mxCell id=\"e\" edge=\"1\" parent=\"1\" source=\"\" target=\"\"/>".into()),
        ("no-cells", String::new()),
    ];
    for (name, cells) in fixed {
        robust_case(out, a, name.to_owned(), wrap_cells(&cells));
    }
    let files: Vec<(&str, &str)> = vec![
        ("no-pages", "<mxfile></mxfile>"),
        ("page-without-model", "<mxfile><diagram name=\"p\"></diagram></mxfile>"),
        ("page-with-words", "<mxfile><diagram name=\"p\">not base64 at all!</diagram></mxfile>"),
        ("page-with-base64-words", "<mxfile><diagram name=\"p\">aGVsbG8gd29ybGQ=</diagram></mxfile>"),
        ("model-without-root", "<mxfile><diagram><mxGraphModel/></diagram></mxfile>"),
        ("empty-root", "<mxfile><diagram><mxGraphModel><root/></mxGraphModel></diagram></mxfile>"),
        ("two-models", "<mxfile><diagram><mxGraphModel><root><mxCell id=\"0\"/></root></mxGraphModel><mxGraphModel><root/></mxGraphModel></diagram></mxfile>"),
        ("bare-model", "<mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/><mxCell id=\"a\" vertex=\"1\" parent=\"1\"/></root></mxGraphModel>"),
        ("other-root", "<svg xmlns=\"http://www.w3.org/2000/svg\"/>"),
        ("html-page", "<!DOCTYPE html><html><body><p>no diagram</p></body></html>"),
        ("doctype-entities", "<?xml version=\"1.0\"?><!DOCTYPE mxfile [<!ENTITY a \"aaaaaaaaaa\"><!ENTITY b \"&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;\"><!ENTITY c \"&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;\"><!ENTITY d \"&c;&c;&c;&c;&c;&c;&c;&c;&c;&c;\"><!ENTITY e \"&d;&d;&d;&d;&d;&d;&d;&d;&d;&d;\"><!ENTITY f \"&e;&e;&e;&e;&e;&e;&e;&e;&e;&e;\"><!ENTITY g \"&f;&f;&f;&f;&f;&f;&f;&f;&f;&f;\"><!ENTITY h \"&g;&g;&g;&g;&g;&g;&g;&g;&g;&g;\">]><mxfile><diagram><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/><mxCell id=\"a\" value=\"&h;\" vertex=\"1\" parent=\"1\"/></root></mxGraphModel></diagram></mxfile>"),
        ("external-entity", "<?xml version=\"1.0\"?><!DOCTYPE mxfile [<!ENTITY x SYSTEM \"file:///etc/hosts\">]><mxfile><diagram><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/><mxCell id=\"a\" value=\"&x;\" vertex=\"1\" parent=\"1\"/></root></mxGraphModel></diagram></mxfile>"),
        ("byte-order-mark", "\u{feff}<mxfile><diagram><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/></root></mxGraphModel></diagram></mxfile>"),
        ("utf-16-declared", "<?xml version=\"1.0\" encoding=\"UTF-16\"?><mxfile><diagram><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/></root></mxGraphModel></diagram></mxfile>"),
    ];
    for (name, text) in files {
        robust_case(out, a, name.to_owned(), text.as_bytes().to_vec());
    }
    // Other pages asked for of a hostile file.
    for (name, arg) in [
        ("page-2-of-a-wild-file", "2"),
        ("page-0-of-a-wild-file", "0"),
    ] {
        out.push(x(
            a,
            name.to_owned(),
            "hostile.drawio",
            wild_page(1),
            XCheck::Robust {
                page: Some(arg.to_owned()),
            },
        ));
    }
    // Large and deep input.
    let many = if quick { 3_000 } else { 20_000 };
    lazy(out, a, "many-shapes", move || {
        let mut cells = String::new();
        for i in 0..many {
            cells.push_str(&format!(
                "<mxCell id=\"s{i}\" value=\"n{i}\" style=\"rounded=1;html=1\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"{}\" y=\"{}\" width=\"80\" height=\"40\" as=\"geometry\"/></mxCell>",
                (i % 100) * 90,
                (i / 100) * 50
            ));
        }
        wrap_cells(&cells)
    });
    lazy(out, a, "many-edges-on-one-shape", move || {
        let mut cells = String::from("<mxCell id=\"hub\" vertex=\"1\" parent=\"1\"><mxGeometry width=\"80\" height=\"40\" as=\"geometry\"/></mxCell>");
        for i in 0..many {
            cells.push_str(&format!(
                "<mxCell id=\"e{i}\" value=\"l\" edge=\"1\" parent=\"1\" source=\"hub\" target=\"hub\"><mxGeometry relative=\"1\" as=\"geometry\"><Array as=\"points\"><mxPoint x=\"{i}\" y=\"200\"/></Array></mxGeometry></mxCell>"
            ));
        }
        wrap_cells(&cells)
    });
    lazy(out, a, "many-clashing-ids", move || {
        let mut cells = String::new();
        for i in 0..many / 4 {
            cells.push_str(&format!(
                "<object label=\"t\" excalidrawId=\"same\" id=\"c{i}\"><mxCell vertex=\"1\" parent=\"1\"><mxGeometry width=\"8\" height=\"4\" as=\"geometry\"/></mxCell></object>"
            ));
        }
        wrap_cells(&cells)
    });
    // Every level is a group, so the output grows with the square of the depth.
    let levels = many.min(3_000);
    lazy(out, a, "deep-parents", move || {
        let mut cells = String::new();
        for i in 0..levels {
            let parent = if i == 0 {
                "1".to_owned()
            } else {
                format!("d{}", i - 1)
            };
            cells.push_str(&format!(
                "<mxCell id=\"d{i}\" value=\"x\" style=\"{}\" vertex=\"1\" parent=\"{parent}\"><mxGeometry x=\"1\" y=\"1\" width=\"8\" height=\"4\" as=\"geometry\"/></mxCell>",
                if i % 2 == 0 { "group" } else { "" }
            ));
        }
        wrap_cells(&cells)
    });
    lazy(out, a, "deep-parents-children-first", move || {
        let mut cells = String::new();
        for i in (0..levels).rev() {
            let parent = if i == 0 {
                "1".to_owned()
            } else {
                format!("d{}", i - 1)
            };
            cells.push_str(&format!(
                "<mxCell id=\"d{i}\" vertex=\"1\" parent=\"{parent}\"><mxGeometry x=\"1\" y=\"1\" width=\"8\" height=\"4\" as=\"geometry\"/></mxCell>"
            ));
        }
        wrap_cells(&cells)
    });
    let deep = if quick { 2_000 } else { 100_000 };
    lazy(out, a, "deep-xml", move || {
        format!(
            "<mxfile>{}{}</mxfile>",
            "<a>".repeat(deep),
            "</a>".repeat(deep)
        )
        .into_bytes()
    });
    lazy(out, a, "deep-xml-in-root", move || {
        wrap_cells(&format!(
            "{}{}",
            "<mxCell>".repeat(deep),
            "</mxCell>".repeat(deep)
        ))
    });
    lazy(out, a, "deep-html-label", move || {
        let label = format!("{}x{}", "&lt;b&gt;".repeat(deep), "&lt;/b&gt;".repeat(deep));
        wrap_cells(&format!(
            "<mxCell id=\"a\" value=\"{label}\" style=\"html=1\" vertex=\"1\" parent=\"1\"/>"
        ))
    });
    lazy(out, a, "unclosed-tags-in-label", move || {
        let label = "&lt;".repeat(deep);
        wrap_cells(&format!(
            "<mxCell id=\"a\" value=\"{label}\" style=\"html=1\" vertex=\"1\" parent=\"1\"/><mxCell id=\"b\" value=\"{}\" style=\"html=1\" vertex=\"1\" parent=\"1\"/>",
            "&lt;style&gt;".repeat(deep / 10)
        ))
    });
    lazy(out, a, "long-style", move || {
        let style: String = (0..deep).map(|i| format!("k{}=v;", i % 5000)).collect();
        wrap_cells(&format!(
            "<mxCell id=\"a\" value=\"x\" style=\"{style}\" vertex=\"1\" parent=\"1\"/>"
        ))
    });
    lazy(out, a, "long-label-lines", move || {
        let label = "line&#10;".repeat(deep);
        wrap_cells(&format!(
            "<mxCell id=\"a\" value=\"{label}\" vertex=\"1\" parent=\"1\"/><mxCell id=\"e\" value=\"{label}\" edge=\"1\" parent=\"1\" source=\"a\" target=\"a\"/>"
        ))
    });
    lazy(out, a, "many-waypoints", move || {
        let points: String = (0..deep)
            .map(|i| format!("<mxPoint x=\"{}\" y=\"{}\"/>", i % 977, i % 613))
            .collect();
        wrap_cells(&format!(
            "<mxCell id=\"e\" value=\"mid\" style=\"curved=1\" edge=\"1\" parent=\"1\"><mxGeometry relative=\"1\" as=\"geometry\"><mxPoint as=\"sourcePoint\"/><mxPoint x=\"5\" as=\"targetPoint\"/><Array as=\"points\">{points}</Array></mxGeometry></mxCell>"
        ))
    });
    lazy(out, a, "many-pages", move || {
        let page = "<diagram name=\"p\"><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/></root></mxGraphModel></diagram>";
        format!("<mxfile>{}</mxfile>", page.repeat(deep / 10)).into_bytes()
    });
    lazy(out, a, "compressed-page-that-grows", move || {
        // A megabyte of one letter per round: small in the file, large once inflated.
        let big = "a".repeat(if deep > 10_000 { 48 << 20 } else { 1 << 20 });
        format!(
            "<mxfile><diagram name=\"p\">{}</diagram></mxfile>",
            xpage::compress(&big)
        )
        .into_bytes()
    });
}

/// How many generated cases an area has.
fn count(key: &str, quick: bool) -> usize {
    let full = match key {
        "out-command" => 60,
        "out-cells" => 400,
        "out-members" => 500,
        "out-text" => 450,
        "out-edges" => 550,
        "out-images" => 250,
        "out-drawn" => 700,
        "out-groups" => 450,
        "out-order" => 400,
        "out-notes" => 350,
        "out-holds" => 300,
        "trip-scene" => 500,
        "trip-page" => 500,
        "trip-drawn" => 400,
        "trip-refs" => 300,
        _ => 0,
    };
    if quick {
        (full / 8).max(12)
    } else {
        full
    }
}

/// The cases of one area of the export.
pub fn cases(a: &'static Area, corpus: &Path, quick: bool) -> Result<Vec<Case>, String> {
    let mut out = Vec::new();
    for h in hand(corpus, a.key)? {
        out.push(x(
            a,
            format!("hand-{}", h.name),
            "page.drawio",
            h.file,
            match h.want {
                Some(want) => XCheck::Expect {
                    want: Box::new(want),
                    page: h.page,
                    mode: Mode::File,
                },
                None => XCheck::Fails {
                    page: h.page,
                    with_o: true,
                },
            },
        ));
    }
    let n = count(a.key, quick);
    match a.key {
        "out-command" => command(&mut out, a, n),
        "out-cells" => generated(&mut out, a, XProfile::Cells, n, 1_000),
        "out-members" => generated(&mut out, a, XProfile::Members, n, 2_000),
        "out-text" => generated(&mut out, a, XProfile::Text, n, 3_000),
        "out-edges" => generated(&mut out, a, XProfile::Edges, n, 4_000),
        "out-images" => generated(&mut out, a, XProfile::Images, n, 5_000),
        "out-drawn" => {
            drawn(&mut out, a);
            generated(&mut out, a, XProfile::Drawn, n, 90_000);
        }
        "out-groups" => generated(&mut out, a, XProfile::Groups, n, 6_000),
        "out-order" => generated(&mut out, a, XProfile::Order, n, 7_000),
        "out-notes" => generated(&mut out, a, XProfile::Notes, n, 8_000),
        "out-holds" => holds(&mut out, a, n),
        "out-robust" => robust(&mut out, a, quick),
        "trip-scene" | "trip-page" | "trip-drawn" | "trip-refs" => trips(&mut out, a, n),
        _ => {}
    }
    Ok(out)
}
