//! Pages and scenes the judge makes itself for the export, from a seed: every style
//! key, label form and structure the export contract reads, in usual and odd forms.
//! Nothing here is copied from anyone's drawings.
//!
//! Coordinates are multiples of 1/8, so that sums over parents are exact in any order.
//! What the contract leaves unsaid is kept out of the pages (see the README, "Kept out
//! of the cases").

use crate::gen::Rng;
use crate::xmodel::{self, XCtx};
use crate::xpage::{Geom, XCell, XPage};
use serde_json::{json, Map, Value};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum XProfile {
    Cells,
    Members,
    Text,
    Edges,
    Images,
    Groups,
    Order,
    Notes,
    Mixed,
    /// For the round trip through the import: nothing the two contracts cannot both
    /// hold, and no id the export has to change.
    Clean,
    /// Mostly shapes Excalidraw has no element for (fourth round): many names, turned,
    /// flipped, labelled, with edges attached and cells below them.
    Drawn,
    /// `Drawn`, for the round trip through the import.
    DrawnClean,
}

impl XProfile {
    fn clean(self) -> bool {
        matches!(self, XProfile::Clean | XProfile::DrawnClean)
    }
}

struct Knobs {
    shapes: usize,
    /// Weights of rectangle, ellipse, diamond, text, image, a shape of rule 9.
    kinds: [usize; 6],
    edges: usize,
    frames: usize,
    groups: usize,
    /// Percent of shapes that get children.
    containers: usize,
    hidden: usize,
    label_cells: usize,
    labels: usize,
    html: usize,
    look: usize,
    bad_colour: usize,
    attrs: usize,
    clashes: usize,
    rotation: usize,
    bad_images: usize,
    odd_ids: usize,
    /// Percent of rule 9 shapes that take their name from the longer list and get the
    /// keys a picture has to deal with.
    drawn: usize,
}

fn knobs(p: XProfile) -> Knobs {
    let base = Knobs {
        shapes: 7,
        kinds: [5, 3, 3, 3, 2, 2],
        edges: 3,
        frames: 1,
        groups: 1,
        containers: 10,
        hidden: 5,
        label_cells: 10,
        labels: 45,
        html: 50,
        look: 35,
        bad_colour: 6,
        attrs: 30,
        clashes: 0,
        rotation: 15,
        bad_images: 30,
        odd_ids: 8,
        drawn: 0,
    };
    match p {
        XProfile::Cells => Knobs {
            kinds: [4, 3, 3, 3, 3, 6],
            hidden: 15,
            label_cells: 30,
            look: 10,
            ..base
        },
        XProfile::Members => Knobs {
            kinds: [6, 4, 4, 2, 1, 1],
            look: 85,
            bad_colour: 15,
            rotation: 50,
            attrs: 70,
            labels: 20,
            ..base
        },
        XProfile::Text => Knobs {
            kinds: [4, 2, 2, 8, 1, 1],
            labels: 90,
            html: 65,
            look: 15,
            edges: 3,
            ..base
        },
        XProfile::Edges => Knobs {
            shapes: 5,
            kinds: [4, 3, 2, 2, 1, 1],
            edges: 7,
            look: 25,
            ..base
        },
        XProfile::Images => Knobs {
            kinds: [2, 1, 1, 1, 9, 0],
            bad_images: 35,
            ..base
        },
        XProfile::Groups => Knobs {
            frames: 3,
            groups: 4,
            containers: 30,
            look: 10,
            hidden: 10,
            ..base
        },
        XProfile::Order => Knobs {
            frames: 2,
            groups: 2,
            attrs: 80,
            clashes: 45,
            labels: 60,
            look: 5,
            ..base
        },
        XProfile::Notes => Knobs {
            kinds: [4, 2, 2, 4, 4, 6],
            edges: 4,
            bad_colour: 25,
            label_cells: 35,
            labels: 60,
            html: 70,
            look: 45,
            odd_ids: 30,
            ..base
        },
        XProfile::Mixed => Knobs {
            frames: 2,
            groups: 2,
            containers: 15,
            ..base
        },
        XProfile::Clean => Knobs {
            frames: 2,
            groups: 2,
            containers: 15,
            odd_ids: 6,
            ..base
        },
        XProfile::Drawn => Knobs {
            kinds: [2, 1, 1, 1, 2, 14],
            edges: 5,
            frames: 2,
            groups: 2,
            containers: 25,
            labels: 60,
            html: 55,
            look: 50,
            bad_colour: 20,
            attrs: 50,
            rotation: 45,
            drawn: 80,
            ..base
        },
        XProfile::DrawnClean => Knobs {
            kinds: [2, 1, 1, 1, 1, 10],
            edges: 4,
            frames: 2,
            groups: 2,
            containers: 20,
            labels: 55,
            look: 40,
            rotation: 40,
            odd_ids: 6,
            drawn: 80,
            ..base
        },
    }
}

/// Image data as a page's style holds it: `data:<mime>,<data>`.
pub const GOOD_IMAGES: [&str; 6] = [
    "data:image/png,iVBORw0KGgoAAAANSUhEUg==",
    "data:image/svg+xml,PHN2Zy8+",
    "data:image/x-icon,AAAB",
    "data:image/vnd.microsoft.icon,AA==",
    "data:image/jpeg,/9j/4AAQ+w==",
    "data:image/gif,R0lGODlhAQABAAAAACw=",
];
const BAD_IMAGES: [&str; 8] = [
    "https://example.org/picture.png",
    "img/lib/clip_art/computers/Server.png",
    "data:text/plain,QUJD",
    "data:image/png,",
    "data:image/PNG,AAAA",
    "data:image/png,AA*A",
    "data:image/,AAAA",
    "stencil.svg",
];
const GOOD_COLOURS: [&str; 10] = [
    "#000000", "#FF0000", "#1e1e1e", "#abc", "#ABC", "none", "default", "#0a5", "#ffffff",
    "#12AbEf",
];
const BAD_COLOURS: [&str; 7] = [
    "red",
    "#12345",
    "#12345678",
    "rgb(1,2,3)",
    "light-dark(#000,#fff)",
    "#ggg",
    "transparent",
];
const PLAIN_LABELS: [&str; 12] = [
    "Alpha",
    "two words",
    "x < y & z > 0",
    "first\nsecond",
    "a\nlonger line\nb",
    "  padded  ",
    "tab\there",
    "caf\u{e9} \u{6f22}\u{5b57}",
    "<b>not html</b>",
    "&amp; stays",
    "\nends\n",
    "q\"uote's",
];
const HTML_LABELS: [&str; 20] = [
    "Plain in html",
    "one<br>two",
    "one<br/>two<br />three",
    "<div>first</div><div>second</div>",
    "<p>para</p>",
    "<b>bold</b> word",
    "<font color=\"#ff0000\">red</font>",
    "<span style=\"font-size: 10px\">small</span> text",
    "&lt;tag&gt; &amp; &quot;q&quot; &apos;s&apos;",
    "a&nbsp;b",
    "&#65;&#x42;&#x4e2d;",
    "<ul><li>one</li><li>two</li></ul>",
    "<h1>Title</h1>body",
    "<style>p { color: red }</style>shown",
    "<br>lead and trail<br>",
    "<div><br></div><div>after an empty line</div>",
    "x &copy; y",
    "<i>a</i><br><u>b</u>",
    "<table><tr><td>cell</td></tr></table>",
    "two  spaces<div>and\ta tab</div>",
];
const MARKERS: [&str; 26] = [
    "none",
    "none",
    "classic",
    "classic",
    "open",
    "openThin",
    "classicThin",
    "block",
    "blockThin",
    "oval",
    "diamond",
    "diamondThin",
    "baseDash",
    "dash",
    "ERone",
    "ERmany",
    "ERoneToMany",
    "ERmandOne",
    "ERzeroToOne",
    "ERzeroToMany",
    "async",
    "box",
    "halfCircle",
    "cross",
    "circlePlus",
    "doubleBlock",
];
const ODD_SHAPES: [&str; 14] = [
    "shape=hexagon",
    "shape=cylinder3",
    "shape=mxgraph.flowchart.decision",
    "shape=process",
    "shape=mxgraph.aws4.resourceIcon.with.a.name.that.is.longer.than.forty.characters",
    "shape=step\u{7f}x",
    "swimlane",
    "triangle",
    "hexagon",
    "cylinder",
    "cloud",
    "actor",
    "line",
    "label",
];
/// More names for a drawn shape. A `shape` value is a name whatever it is: one that no
/// renderer knows, one in another case, one that says rectangle and an empty one are
/// drawn shapes like the rest (rule 8 asks for no `shape` key at all; ruling 2).
const DRAWN_SHAPES: [&str; 49] = [
    "ellipse;shape=cloud",
    "rhombus;shape=hexagon",
    "shape=cylinder3;ellipse",
    "shape=process;rhombus",
    "shape=",
    "shape=cloud",
    "shape=actor",
    "shape=note",
    "shape=card",
    "shape=cube",
    "shape=parallelogram",
    "shape=trapezoid",
    "shape=document",
    "shape=tape",
    "shape=datastore",
    "shape=umlActor",
    "shape=callout",
    "shape=singleArrow",
    "shape=doubleArrow",
    "shape=offPageConnector",
    "shape=dataStorage",
    "shape=internalStorage",
    "shape=corner",
    "shape=tee",
    "shape=cross",
    "shape=step",
    "shape=delay",
    "shape=display",
    "shape=manualInput",
    "shape=or",
    "shape=xor",
    "shape=sumEllipse",
    "shape=lineEllipse",
    "shape=partialRectangle",
    "shape=triangle",
    "shape=swimlane",
    "shape=folder",
    "shape=umlLifeline",
    "shape=mxgraph.basic.star",
    "shape=mxgraph.flowchart.terminator",
    "shape=mxgraph.bpmn.shape",
    "shape=no.such.shape",
    "shape=Ellipse",
    "shape=rectangle",
    "shape=a b",
    "shape=\u{e9}toile",
    "icon",
    "cloud",
    "cylinder",
];
/// Keys a picture has to deal with; none of them changes the element.
const DRAWN_KEYS: [&str; 18] = [
    "noLabel=1",
    "noLabel=0",
    "shadow=1",
    "gradientColor=#ff0000",
    "gradientDirection=east",
    "size=0.3",
    "perimeter=ellipsePerimeter",
    "labelPosition=right",
    "verticalLabelPosition=top",
    "labelBackgroundColor=#ffff00",
    "labelBorderColor=#000000",
    "spacingTop=8",
    "startSize=30",
    "direction=south",
    "boundedLbl=1",
    "backgroundOutline=1",
    "darkOpacity=0.05",
    "arcSize=20",
];
const FONTS: [&str; 12] = [
    "Virgil",
    "Helvetica",
    "Cascadia",
    "Excalifont",
    "Nunito",
    "Lilita One",
    "Comic Shanns",
    "Liberation Sans",
    "Assistant",
    "Arial",
    "Verdana",
    "helvetica",
];

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Rect,
    Ellipse,
    Diamond,
    Text,
    Image,
    Odd,
    Frame,
    Group,
}

struct Slot {
    cell: XCell,
    kids: Vec<usize>,
    depth: usize,
    kind: Option<Shape>,
}

struct Gen {
    rng: Rng,
    k: Knobs,
    clean: bool,
    /// The steps of a coordinate's fraction.
    parts: usize,
    slots: Vec<Slot>,
    next: usize,
    /// Slots that may take children.
    parents: Vec<usize>,
    /// Slots an edge may name as an end.
    targets: Vec<usize>,
    edges: Vec<usize>,
    used_ids: Vec<String>,
}

/// A coordinate: whole, or with a fraction in steps of 1/`parts`. Eighths give numbers
/// of three decimals, which the export has to round; quarters survive two decimals,
/// so that a round trip through the import brings them back as they were.
fn eighths(rng: &mut Rng, low: i64, high: i64, parts: usize) -> f64 {
    let span = (high - low).max(1) as usize;
    let whole = low + rng.below(span) as i64;
    if rng.chance(35) {
        whole as f64 + rng.below(parts) as f64 / parts as f64
    } else {
        whole as f64
    }
}

impl Gen {
    fn fresh_id(&mut self) -> String {
        self.next += 1;
        let n = self.next;
        if self.rng.chance(self.k.odd_ids) {
            let forms = [
                format!("id {n}"),
                format!("\u{e9}{n}"),
                format!("a\"{n}"),
                format!("<{n}>"),
                format!("{n}&x"),
                format!("Kq3-x_{n}"),
            ];
            let mut id = forms[self.rng.below(forms.len())].clone();
            if !self.clean && self.rng.chance(15) {
                id = format!("del\u{7f}{n}");
            }
            return id;
        }
        format!("c{n}")
    }

    fn add(&mut self, parent: usize, mut cell: XCell, kind: Option<Shape>) -> usize {
        cell.visible = true;
        let depth = self.slots[parent].depth + 1;
        let at = self.slots.len();
        self.slots.push(Slot {
            cell,
            kids: Vec::new(),
            depth,
            kind,
        });
        self.slots[parent].kids.push(at);
        at
    }

    fn colour(&mut self, may_be_bad: bool) -> String {
        if may_be_bad && self.rng.chance(self.k.bad_colour) {
            (*self.rng.pick(&BAD_COLOURS)).to_owned()
        } else {
            (*self.rng.pick(&GOOD_COLOURS)).to_owned()
        }
    }

    /// Stroke, fill and the like. `fill`: the result uses the fill colour.
    fn look(&mut self, s: &mut Vec<String>, stroke: bool, fill: bool) {
        let often = self.k.look;
        if self.rng.chance(often) {
            let c = self.colour(stroke);
            if self.rng.chance(12) {
                s.push("strokeColor=#111111".to_owned());
            }
            s.push(format!("strokeColor={c}"));
        }
        if self.rng.chance(often) {
            let c = self.colour(fill);
            s.push(format!("fillColor={c}"));
        }
        if self.rng.chance(often / 2) {
            s.push(format!(
                "fillStyle={}",
                self.rng
                    .pick(&["hachure", "cross-hatch", "zigzag", "solid", "dots", "auto"])
            ));
        }
        if self.rng.chance(often / 2) {
            match self.rng.below(10) {
                0 => s.push("sketch=0".to_owned()),
                1 => s.push("jiggle=2".to_owned()),
                _ => {
                    s.push("sketch=1".to_owned());
                    if self.rng.chance(65) {
                        s.push(format!(
                            "jiggle={}",
                            self.rng.pick(&["0", "1", "2", "1.5", "-1", "x", "2.25"])
                        ));
                    }
                }
            }
        }
        if self.rng.chance(often / 2) {
            s.push(format!(
                "strokeWidth={}",
                self.rng
                    .pick(&["1", "2", "4", "0.5", "2.25", "0", "-1", "thick", "3.125"])
            ));
        }
        if self.rng.chance(often / 2) {
            if self.rng.chance(85) {
                s.push("dashed=1".to_owned());
            } else {
                s.push("dashed=0".to_owned());
            }
            if self.rng.chance(70) {
                s.push(format!(
                    "dashPattern={}",
                    self.rng
                        .pick(&["1 3", "1.5 8", "8 8", "4 4", "3.99 2", "12 4", "x 2", "3"])
                ));
            }
        }
        if self.rng.chance(often / 2) {
            s.push(format!(
                "opacity={}",
                self.rng
                    .pick(&["0", "50", "100", "150", "-20", "33.333", "75.5", "99.995"])
            ));
        }
        if self.rng.chance(often / 3) {
            s.push(
                (*self.rng.pick(&[
                    "shadow=1",
                    "gradientColor=#ffffff",
                    "labelPosition=left",
                    "spacing=4",
                    "locked=1",
                    "glass=1",
                    "aspect=fixed",
                    "pointerEvents=0",
                ]))
                .to_owned(),
            );
        }
    }

    fn rotation(&mut self, s: &mut Vec<String>) {
        if self.rng.chance(self.k.rotation) {
            s.push(format!(
                "rotation={}",
                self.rng.pick(&[
                    "90", "45", "180", "270", "359.99", "360", "450", "-90", "12.5", "0.01", "720",
                    "33.3333", "0"
                ])
            ));
        }
    }

    fn fonts(&mut self, s: &mut Vec<String>, has_text: bool, align: bool) {
        let often = if has_text { 45 } else { 8 };
        if self.rng.chance(often) {
            s.push(format!(
                "fontSize={}",
                self.rng
                    .pick(&["8", "12", "14", "20", "13.5", "0", "-2", "big", "16"])
            ));
        }
        if self.rng.chance(often) {
            s.push(format!("fontFamily={}", self.rng.pick(&FONTS)));
        }
        if self.rng.chance(often) {
            // A font colour that is not understood is given only where a text is made.
            let c = self.colour(has_text);
            s.push(format!("fontColor={c}"));
        }
        if align && self.rng.chance(often) {
            s.push(format!(
                "align={}",
                self.rng.pick(&["left", "center", "right", "justify"])
            ));
        }
        if align && self.rng.chance(often) {
            s.push(format!(
                "verticalAlign={}",
                self.rng.pick(&["top", "middle", "bottom", "baseline"])
            ));
        }
    }

    /// A label and whether it needs `html=1`.
    fn label(&mut self) -> (String, bool) {
        if self.rng.chance(self.k.html) {
            ((*self.rng.pick(&HTML_LABELS)).to_owned(), true)
        } else {
            let mut l = (*self.rng.pick(&PLAIN_LABELS)).to_owned();
            if !self.clean && self.rng.chance(8) {
                l.push('\u{7f}');
            }
            (l, self.rng.chance(40))
        }
    }

    fn wrap(&mut self, cell: &mut XCell, may_clash: bool) {
        if !self.rng.chance(self.k.attrs) {
            return;
        }
        cell.wrapper = Some(if self.rng.chance(85) {
            "object"
        } else {
            "UserObject"
        });
        if self.rng.chance(70) {
            let id = if may_clash && self.rng.chance(self.k.clashes) && !self.used_ids.is_empty() {
                let other = self.rng.pick(&self.used_ids).clone();
                if self.rng.chance(25) {
                    format!("{other}-label")
                } else {
                    other
                }
            } else if !self.clean && self.rng.chance(6) {
                String::new()
            } else {
                self.next += 1;
                format!("ex{}", self.next)
            };
            cell.attrs.push(("excalidrawId".to_owned(), id));
        }
        if self.rng.chance(60) {
            let seed = self.rng.pick(&[
                "5",
                "0",
                "007",
                "1234567890",
                "9007199254740992",
                "9007199254740993",
                "12.0",
                "-3",
                "abc",
                "",
                "4294967296",
                "99999999999999999999999",
            ]);
            cell.attrs
                .push(("excalidrawSeed".to_owned(), (*seed).to_owned()));
        }
        if self.rng.chance(50) {
            let link = self.rng.pick(&[
                "https://example.org/a?b=1&c=2",
                "http://example.org",
                "mailto:someone@example.org",
                "ftp://example.org/file",
                "data:page/id,abc",
                "javascript:void(0)",
                "",
                "HTTPS://example.org",
            ]);
            cell.attrs.push(("link".to_owned(), (*link).to_owned()));
        }
        if self.rng.chance(15) {
            cell.attrs.push(("note".to_owned(), "kept data".to_owned()));
        }
    }

    fn geometry(&mut self, depth: usize, leaf: bool) -> Option<Geom> {
        if leaf && !self.clean && self.rng.chance(3) {
            return None;
        }
        let near = depth > 1;
        let (x, y) = if near {
            (
                eighths(&mut self.rng, -20, 160, self.parts),
                eighths(&mut self.rng, -20, 120, self.parts),
            )
        } else {
            (
                eighths(&mut self.rng, -200, 800, self.parts),
                eighths(&mut self.rng, -200, 600, self.parts),
            )
        };
        let mut w = eighths(&mut self.rng, 10, 220, self.parts);
        let mut h = eighths(&mut self.rng, 10, 140, self.parts);
        if leaf && self.rng.chance(4) {
            w = -w;
        }
        if leaf && self.rng.chance(4) {
            h = -h;
        }
        if leaf && self.rng.chance(3) {
            w = 0.0;
        }
        Some(Geom {
            x,
            y,
            w,
            h,
            ..Geom::default()
        })
    }

    fn pick_kind(&mut self) -> Shape {
        let total: usize = self.k.kinds.iter().sum();
        let mut at = self.rng.below(total);
        for (i, w) in self.k.kinds.iter().enumerate() {
            if at < *w {
                return [
                    Shape::Rect,
                    Shape::Ellipse,
                    Shape::Diamond,
                    Shape::Text,
                    Shape::Image,
                    Shape::Odd,
                ][i];
            }
            at -= w;
        }
        Shape::Rect
    }

    fn shape(&mut self, parent: usize, kind: Shape, leaf: bool) -> usize {
        let id = self.fresh_id();
        let depth = self.slots[parent].depth + 1;
        let mut s: Vec<String> = Vec::new();
        let (mut label, mut html) = if self.rng.chance(self.k.labels) {
            self.label()
        } else {
            (String::new(), self.rng.chance(50))
        };
        // A token may stand anywhere in a style.
        let late = self.rng.chance(15);
        let mut token = None;
        match kind {
            Shape::Rect => {
                if self.rng.chance(35) {
                    s.push(format!("rounded={}", self.rng.below(2)));
                }
                if self.rng.chance(30) {
                    s.push("whiteSpace=wrap".to_owned());
                }
            }
            Shape::Ellipse => {
                if self.rng.chance(65) {
                    token = Some("ellipse");
                } else {
                    s.push("shape=ellipse".to_owned());
                }
                if self.rng.chance(15) {
                    s.push("rounded=1".to_owned());
                }
            }
            Shape::Diamond => {
                if self.rng.chance(65) {
                    token = Some("rhombus");
                } else {
                    s.push("shape=rhombus".to_owned());
                }
                if self.rng.chance(35) {
                    s.push(format!("rounded={}", self.rng.below(2)));
                }
            }
            Shape::Text => {
                token = Some("text");
                if self.rng.chance(45) {
                    s.push("whiteSpace=wrap".to_owned());
                }
                if label.is_empty() && self.rng.chance(85) {
                    (label, html) = self.label();
                }
            }
            Shape::Image => {
                if self.rng.chance(50) {
                    token = Some("image");
                } else {
                    s.push("shape=image".to_owned());
                }
                if self.rng.chance(self.k.bad_images) {
                    if self.rng.chance(85) {
                        s.push(format!("image={}", self.rng.pick(&BAD_IMAGES)));
                    }
                } else {
                    s.push(format!("image={}", self.rng.pick(&GOOD_IMAGES)));
                }
                for flip in ["flipH", "flipV"] {
                    if self.rng.chance(25) {
                        s.push(format!(
                            "{flip}={}",
                            if self.rng.chance(75) { 1 } else { 0 }
                        ));
                    }
                }
                if self.rng.chance(30) {
                    s.push("imageAspect=0".to_owned());
                }
            }
            Shape::Odd => {
                let more = self.rng.chance(self.k.drawn);
                let odd = if more {
                    *self.rng.pick(&DRAWN_SHAPES)
                } else {
                    *self.rng.pick(&ODD_SHAPES)
                };
                if odd.contains('=') {
                    s.push(odd.to_owned());
                } else {
                    token = Some(odd);
                }
                if self.rng.chance(25) {
                    s.push("rounded=1".to_owned());
                }
                if more {
                    for flip in ["flipH", "flipV"] {
                        if self.rng.chance(20) {
                            s.push(format!(
                                "{flip}={}",
                                if self.rng.chance(80) { 1 } else { 0 }
                            ));
                        }
                    }
                    if self.rng.chance(20) {
                        s.push("verticalLabelPosition=bottom".to_owned());
                    }
                    if self.rng.chance(15) {
                        s.push("whiteSpace=wrap".to_owned());
                    }
                    for _ in 0..self.rng.below(3) {
                        s.push((*self.rng.pick(&DRAWN_KEYS)).to_owned());
                    }
                }
            }
            Shape::Frame => {
                if self.rng.chance(20) {
                    token = Some("swimlane");
                    s.push("startSize=20".to_owned());
                }
                s.push("container=1".to_owned());
                if self.rng.chance(40) {
                    s.push("collapsible=0".to_owned());
                }
            }
            Shape::Group => token = Some("group"),
        }
        let image = kind == Shape::Image;
        let good_image = image
            && s.iter().any(|e| {
                e.strip_prefix("image=")
                    .is_some_and(|v| xmodel::image_url(v).is_some())
            });
        if good_image && !label.is_empty() {
            // Whether formatting in the label of an image is noted is not said.
            (label, html) = ((*self.rng.pick(&PLAIN_LABELS)).to_owned(), false);
        }
        // Colours not understood are given only where the result uses the colour.
        let uses_stroke = !matches!(kind, Shape::Frame | Shape::Group | Shape::Text) && !good_image;
        self.look(&mut s, uses_stroke, uses_stroke);
        if !matches!(kind, Shape::Frame | Shape::Group) {
            self.rotation(&mut s);
        }
        let text_made =
            !label.is_empty() && !matches!(kind, Shape::Frame | Shape::Group) && !good_image;
        self.fonts(&mut s, text_made, true);
        if html {
            s.push("html=1".to_owned());
        }
        if let Some(t) = token {
            if late && !s.is_empty() {
                let at = 1 + self.rng.below(s.len());
                s.insert(at, t.to_owned());
            } else {
                s.insert(0, t.to_owned());
            }
        }
        let mut style = s.join(";");
        if self.rng.chance(60) && !style.is_empty() {
            style.push(';');
        }
        let mut cell = XCell {
            id: id.clone(),
            label,
            style,
            vertex: true,
            collapsed: self.rng.chance(4),
            geom: self.geometry(depth, leaf),
            ..XCell::default()
        };
        if kind == Shape::Group {
            cell.label.clear();
        }
        let bare = leaf && cell.label.is_empty();
        self.wrap(&mut cell, bare);
        self.used_ids.push(
            cell.attr("excalidrawId")
                .filter(|e| !e.is_empty())
                .unwrap_or(&cell.id)
                .to_owned(),
        );
        let at = self.add(parent, cell, Some(kind));
        self.targets.push(at);
        at
    }

    fn point(&mut self) -> (f64, f64) {
        (
            eighths(&mut self.rng, -250, 850, self.parts),
            eighths(&mut self.rng, -250, 650, self.parts),
        )
    }

    fn edge(&mut self) {
        let parent = if self.rng.chance(75) {
            1
        } else {
            *self.rng.pick(&self.parents)
        };
        let id = self.fresh_id();
        let mut s: Vec<String> = Vec::new();
        let (label, html) = if self.rng.chance(self.k.labels * 2 / 3) {
            self.label()
        } else {
            (String::new(), self.rng.chance(50))
        };
        if self.rng.chance(35) {
            s.push(format!(
                "edgeStyle={}",
                self.rng.pick(&[
                    "orthogonalEdgeStyle",
                    "elbowEdgeStyle",
                    "entityRelationEdgeStyle"
                ])
            ));
        }
        if self.rng.chance(25) {
            s.push(format!(
                "curved={}",
                if self.rng.chance(85) { 1 } else { 0 }
            ));
        }
        if self.rng.chance(20) {
            s.push("rounded=1".to_owned());
        }
        for (key, fill) in [("startArrow", "startFill"), ("endArrow", "endFill")] {
            if self.rng.chance(60) {
                s.push(format!("{key}={}", self.rng.pick(&MARKERS)));
            }
            if self.rng.chance(40) {
                s.push(format!("{fill}={}", self.rng.below(2)));
            }
        }
        self.look(&mut s, true, false);
        if self.rng.chance(self.k.rotation / 3) {
            s.push("rotation=90".to_owned());
        }
        let clean = self.clean;
        self.fonts(&mut s, !label.is_empty(), !clean);
        if html {
            s.push("html=1".to_owned());
        }
        let mut g = Geom {
            relative: true,
            ..Geom::default()
        };
        let mut cell = XCell {
            id,
            label,
            edge: true,
            ..XCell::default()
        };
        for end in 0..2 {
            let mut named = None;
            if self.rng.chance(55) && !self.targets.is_empty() {
                let t = *self.rng.pick(&self.targets);
                named = Some(self.slots[t].cell.id.clone());
                if self.rng.chance(4) {
                    named = Some("not-a-cell".to_owned());
                } else if self.rng.chance(4) && !self.edges.is_empty() {
                    let e = *self.rng.pick(&self.edges);
                    named = Some(self.slots[e].cell.id.clone());
                }
            }
            let chance = if named.is_some() { 45 } else { 96 };
            let pt = self.rng.chance(chance).then(|| self.point());
            if end == 0 {
                cell.source = named;
                g.source_point = pt;
            } else {
                cell.target = named;
                g.target_point = pt;
            }
        }
        let wps = if self.rng.chance(45) {
            1 + self.rng.below(3)
        } else {
            0
        };
        for _ in 0..wps {
            let p = self.point();
            g.points.push(p);
        }
        cell.geom = Some(g);
        cell.style = s.join(";");
        let bare = cell.label.is_empty();
        self.wrap(&mut cell, bare);
        self.used_ids.push(
            cell.attr("excalidrawId")
                .filter(|e| !e.is_empty())
                .unwrap_or(&cell.id)
                .to_owned(),
        );
        let at = self.add(parent, cell, None);
        self.edges.push(at);
        if self.rng.chance(self.k.label_cells) {
            let lid = self.fresh_id();
            let (text, _) = self.label();
            let label_cell = XCell {
                id: lid,
                label: text,
                style: "edgeLabel;html=1;align=center;verticalAlign=middle;resizable=0;points=[];"
                    .to_owned(),
                vertex: true,
                geom: Some(Geom {
                    x: -0.5,
                    relative: true,
                    ..Geom::default()
                }),
                ..XCell::default()
            };
            let l = self.add(at, label_cell, None);
            if self.rng.chance(30) {
                let kid = self.fresh_id();
                let below = XCell {
                    id: kid,
                    label: "below a label cell".to_owned(),
                    style: "ellipse;html=1".to_owned(),
                    vertex: true,
                    geom: Some(Geom {
                        w: 10.0,
                        h: 10.0,
                        ..Geom::default()
                    }),
                    ..XCell::default()
                };
                self.add(l, below, None);
            }
        }
    }

    fn flatten(&self, at: usize, parent: Option<&str>, out: &mut Vec<XCell>) {
        let mut cell = self.slots[at].cell.clone();
        cell.parent = parent.map(str::to_owned);
        let id = cell.id.clone();
        out.push(cell);
        for k in &self.slots[at].kids {
            self.flatten(*k, Some(&id), out);
        }
    }
}

fn build(seed: u64, p: XProfile) -> XPage {
    let mut g = Gen {
        rng: Rng::new(seed),
        k: knobs(p),
        clean: p.clean(),
        parts: if p.clean() { 4 } else { 8 },
        slots: Vec::new(),
        next: 1,
        parents: Vec::new(),
        targets: Vec::new(),
        edges: Vec::new(),
        used_ids: Vec::new(),
    };
    let plain = |id: &str| XCell {
        id: id.to_owned(),
        visible: true,
        ..XCell::default()
    };
    g.slots.push(Slot {
        cell: plain("0"),
        kids: Vec::new(),
        depth: 0,
        kind: None,
    });
    g.add(0, plain("1"), None);
    g.parents.push(1);
    let mut layers = vec![1];
    if g.rng.chance(20) {
        let mut second = plain("layer2");
        if g.rng.chance(40) {
            second.style = "locked=1".to_owned();
        }
        let l = g.add(0, second, None);
        if g.rng.chance(25) {
            g.slots[l].cell.visible = false;
        }
        g.parents.push(l);
        layers.push(l);
    }
    let frames = g.rng.below(g.k.frames + 1);
    for _ in 0..frames {
        let layer = *g.rng.pick(&layers);
        let f = g.shape(layer, Shape::Frame, false);
        g.parents.push(f);
    }
    let groups = g.rng.below(g.k.groups + 1);
    for _ in 0..groups {
        let parent = *g.rng.pick(&g.parents);
        if g.slots[parent].depth >= 4 {
            continue;
        }
        let at = g.shape(parent, Shape::Group, false);
        g.parents.push(at);
    }
    // A container that is no frame: under a group, or turned.
    if g.rng.chance(g.k.frames * 12) {
        let parent = *g.rng.pick(&g.parents);
        let at = g.shape(parent, Shape::Frame, false);
        if g.slots[parent].depth == 1 {
            g.slots[at].cell.style = format!("rotation=30;{}", g.slots[at].cell.style);
        }
        g.parents.push(at);
    }
    let shapes = 1 + g.rng.below(g.k.shapes);
    for _ in 0..shapes {
        let parent = *g.rng.pick(&g.parents);
        let kind = g.pick_kind();
        let holds = g.rng.chance(g.k.containers) && g.slots[parent].depth < 4;
        let at = g.shape(parent, kind, !holds);
        if holds {
            g.parents.push(at);
            let inner = g.pick_kind();
            g.shape(at, inner, true);
        }
    }
    let edges = g.rng.below(g.k.edges + 1);
    for _ in 0..edges {
        g.edge();
    }
    for at in 2..g.slots.len() {
        if g.slots[at].depth >= 2 && g.rng.chance(g.k.hidden) {
            g.slots[at].cell.visible = false;
        }
    }
    // An empty text shape with cells below it would be a group and a left-out line at
    // once, which the contract's first "What holds" excludes: such a text gets a label.
    for at in 0..g.slots.len() {
        if g.slots[at].kind == Some(Shape::Text)
            && !g.slots[at].kids.is_empty()
            && xmodel::label_text(
                &g.slots[at].cell.label,
                g.slots[at].cell.style.contains("html=1"),
                &XCtx::expecting(),
            )
            .0
            .is_empty()
        {
            g.slots[at].cell.label = "holder".to_owned();
        }
    }
    let mut page = XPage {
        name: "Page-1".to_owned(),
        background: None,
        cells: Vec::new(),
    };
    if g.rng.chance(30) {
        page.background = Some(
            (*g.rng
                .pick(&["#ffffff", "#F0F0F0", "#abc", "#123456", "red", "#1234"]))
            .to_owned(),
        );
    }
    g.flatten(0, None, &mut page.cells);
    page
}

/// A page, from a seed. Pages on which an attached end has its neighbouring point on
/// the border of the box are passed over.
pub fn page(seed: u64, p: XProfile) -> XPage {
    let mut try_seed = seed;
    for _ in 0..50 {
        let page = build(try_seed, p);
        // A page with a drawn shape that ruling 4 of the fourth round leaves open has
        // more than one right answer and is passed over too.
        let want = xmodel::export(&page, &XCtx::expecting());
        if !want.fragile && want.doubtful == 0 {
            return page;
        }
        try_seed = try_seed.wrapping_mul(31).wrapping_add(0x5151);
    }
    XPage::new("Page-1")
}

/// A scene as Excalidraw writes one, for the round trip through the import: every
/// member in its usual form, bound texts, bindings, frames, groups one level deep.
pub fn trip_scene(seed: u64) -> Value {
    let mut rng = Rng::new(seed ^ 0x7719);
    let colours = [
        "#1e1e1e", "#e03131", "#2f9e44", "#1971c2", "#f08c00", "#000000",
    ];
    let fills = [
        "transparent",
        "transparent",
        "#ffc9c9",
        "#b2f2bb",
        "#a5d8ff",
        "#ffffff",
    ];
    let heads = [
        "arrow",
        "bar",
        "circle",
        "circle_outline",
        "triangle",
        "triangle_outline",
        "diamond",
        "diamond_outline",
        "dot",
        "crowfoot_one",
        "crowfoot_many",
        "crowfoot_one_or_many",
        "cardinality_one",
        "cardinality_exactly_one",
        "cardinality_zero_or_one",
        "cardinality_zero_or_many",
    ];
    let texts = [
        "Label",
        "two words",
        "a < b & c",
        "line one\nline two",
        "caf\u{e9}",
        "<b>literal</b> &amp;",
        " spaced ",
    ];
    let mut next = 0usize;
    let mut elements: Vec<Value> = Vec::new();
    let mut files = Map::new();
    let frames: Vec<String> = (0..rng.below(3)).map(|i| format!("frame{i}")).collect();
    let common = |rng: &mut Rng, id: &str, kind: &str, x: f64, y: f64, w: f64, h: f64| {
        let mut m = Map::new();
        m.insert("id".into(), json!(id));
        m.insert("type".into(), json!(kind));
        m.insert("x".into(), json!(x));
        m.insert("y".into(), json!(y));
        m.insert("width".into(), json!(w));
        m.insert("height".into(), json!(h));
        m.insert("angle".into(), json!(0));
        m.insert("strokeColor".into(), json!(*rng.pick(&colours)));
        m.insert("backgroundColor".into(), json!(*rng.pick(&fills)));
        m.insert(
            "fillStyle".into(),
            json!(*rng.pick(&["hachure", "cross-hatch", "zigzag", "solid"])),
        );
        m.insert(
            "strokeWidth".into(),
            json!(*rng.pick(&[1.0, 2.0, 4.0, 0.5])),
        );
        m.insert(
            "strokeStyle".into(),
            json!(*rng.pick(&["solid", "solid", "dashed", "dotted"])),
        );
        m.insert("roughness".into(), json!(rng.below(3)));
        m.insert(
            "opacity".into(),
            json!(*rng.pick(&[100, 100, 100, 80, 50, 0, 25])),
        );
        m.insert("groupIds".into(), json!([]));
        m.insert("frameId".into(), Value::Null);
        m.insert("roundness".into(), Value::Null);
        match rng.below(5) {
            0 => {}
            1 => {
                m.insert("seed".into(), json!(12.5));
            }
            _ => {
                m.insert("seed".into(), json!(rng.below(2_000_000_000)));
            }
        }
        m.insert("version".into(), json!(1 + rng.below(40)));
        m.insert("versionNonce".into(), json!(rng.below(1_000_000)));
        m.insert("isDeleted".into(), json!(false));
        m.insert("boundElements".into(), json!([]));
        m.insert("updated".into(), json!(1_700_000_000_000u64));
        m.insert(
            "link".into(),
            match rng.below(6) {
                0 => json!("https://example.org/page?x=1"),
                1 => json!("mailto:a@example.org"),
                _ => Value::Null,
            },
        );
        m.insert("locked".into(), json!(false));
        m.insert("index".into(), json!(format!("a{}", rng.below(90))));
        m
    };
    let place = |rng: &mut Rng| {
        (
            eighths(rng, -100, 700, 4),
            eighths(rng, -100, 500, 4),
            eighths(rng, 20, 200, 4),
            eighths(rng, 20, 120, 4),
        )
    };
    let turn = |rng: &mut Rng, m: &mut Map<String, Value>| {
        if rng.chance(25) {
            m.insert("angle".into(), json!(rng.below(628) as f64 / 100.0));
        }
    };
    let text_of = |rng: &mut Rng, m: &mut Map<String, Value>, holder: Option<&str>| {
        let t = *rng.pick(&texts);
        m.insert("text".into(), json!(t));
        m.insert("originalText".into(), json!(t));
        m.insert(
            "fontSize".into(),
            json!(*rng.pick(&[16.0, 20.0, 28.0, 13.5])),
        );
        m.insert(
            "fontFamily".into(),
            json!(*rng.pick(&[1, 2, 3, 5, 6, 7, 8, 9, 10])),
        );
        m.insert(
            "textAlign".into(),
            json!(*rng.pick(&["left", "center", "right"])),
        );
        m.insert(
            "verticalAlign".into(),
            json!(*rng.pick(&["top", "middle", "bottom"])),
        );
        m.insert("containerId".into(), json!(holder));
        m.insert("lineHeight".into(), json!(1.25));
        m.insert(
            "autoResize".into(),
            json!(holder.is_some() || rng.chance(60)),
        );
        m.insert("backgroundColor".into(), json!("transparent"));
    };
    // Shapes an edge may be bound to, with their boxes.
    let mut shapes: Vec<String> = Vec::new();
    // Per element that becomes a cell: its place in `elements`.
    let mut members: Vec<usize> = Vec::new();
    let count = 2 + rng.below(6);
    for _ in 0..count {
        next += 1;
        let id = format!("el{next}");
        let (x, y, w, h) = place(&mut rng);
        match rng.below(10) {
            0..=4 => {
                let kind = *rng.pick(&["rectangle", "ellipse", "diamond"]);
                let mut m = common(&mut rng, &id, kind, x, y, w, h);
                turn(&mut rng, &mut m);
                if rng.chance(40) {
                    m.insert(
                        "roundness".into(),
                        json!({"type": if kind == "rectangle" { 3 } else { 2 }}),
                    );
                }
                let with_text = rng.chance(45);
                if with_text {
                    m.insert(
                        "boundElements".into(),
                        json!([{"id": format!("{id}t"), "type": "text"}]),
                    );
                }
                members.push(elements.len());
                elements.push(Value::Object(m));
                if with_text {
                    let mut t = common(
                        &mut rng,
                        &format!("{id}t"),
                        "text",
                        x + 5.0,
                        y + 5.0,
                        40.0,
                        25.0,
                    );
                    text_of(&mut rng, &mut t, Some(&id));
                    elements.push(Value::Object(t));
                }
                shapes.push(id);
            }
            5 | 6 => {
                let mut m = common(&mut rng, &id, "text", x, y, w, 25.0);
                turn(&mut rng, &mut m);
                text_of(&mut rng, &mut m, None);
                members.push(elements.len());
                elements.push(Value::Object(m));
                shapes.push(id);
            }
            7 => {
                let mut m = common(&mut rng, &id, "image", x, y, w, h);
                turn(&mut rng, &mut m);
                let file = format!("file{next}");
                let url = *rng.pick(&crate::gen::GOOD_URLS);
                files.insert(
                    file.clone(),
                    json!({"id": file, "mimeType": "image/png", "dataURL": url, "created": 1}),
                );
                m.insert("fileId".into(), json!(file));
                m.insert("status".into(), json!("saved"));
                m.insert(
                    "scale".into(),
                    json!([if rng.chance(20) { -1 } else { 1 }, 1]),
                );
                m.insert("crop".into(), Value::Null);
                members.push(elements.len());
                elements.push(Value::Object(m));
                shapes.push(id);
            }
            _ => {
                let mut m = common(&mut rng, &id, "freedraw", x, y, 30.0, 20.0);
                m.insert("points".into(), json!([[0, 0], [10, 5], [30, 20]]));
                members.push(elements.len());
                elements.push(Value::Object(m));
            }
        }
    }
    let edges = rng.below(4);
    for _ in 0..edges {
        next += 1;
        let id = format!("el{next}");
        let arrow = rng.chance(65);
        let (x, y, _, _) = place(&mut rng);
        let mut pts = vec![(0.0, 0.0)];
        for _ in 0..1 + rng.below(3) {
            pts.push((
                eighths(&mut rng, -150, 150, 4),
                eighths(&mut rng, -150, 150, 4),
            ));
        }
        let (mut lx, mut ly, mut hx, mut hy) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for p in &pts {
            lx = lx.min(p.0);
            ly = ly.min(p.1);
            hx = hx.max(p.0);
            hy = hy.max(p.1);
        }
        let mut m = common(
            &mut rng,
            &id,
            if arrow { "arrow" } else { "line" },
            x,
            y,
            hx - lx,
            hy - ly,
        );
        m.insert("backgroundColor".into(), json!("transparent"));
        m.insert(
            "points".into(),
            Value::Array(pts.iter().map(|p| json!([p.0, p.1])).collect()),
        );
        if rng.chance(30) && pts.len() >= 3 {
            m.insert("roundness".into(), json!({"type": 2}));
        }
        m.insert("lastCommittedPoint".into(), Value::Null);
        m.insert("elbowed".into(), json!(false));
        let (mut start, mut end) = (Value::Null, Value::Null);
        // An arrow without heads comes back as a line, a line with a head as an arrow
        // (ruling 16).
        let headed = if arrow {
            !rng.chance(12)
        } else {
            rng.chance(12)
        };
        if headed {
            if rng.chance(85) {
                end = json!(*rng.pick(&heads));
            }
            if rng.chance(30) || end.is_null() {
                start = json!(*rng.pick(&heads));
            }
        }
        // A turned edge comes back with its points turned.
        if rng.chance(25) {
            turn(&mut rng, &mut m);
        }
        m.insert("startArrowhead".into(), start);
        m.insert("endArrowhead".into(), end);
        for key in ["startBinding", "endBinding"] {
            let to = if rng.chance(40) && !shapes.is_empty() {
                Some(rng.pick(&shapes).clone())
            } else if rng.chance(10) && !frames.is_empty() {
                Some(rng.pick(&frames).clone())
            } else {
                None
            };
            m.insert(
                key.into(),
                match to {
                    Some(to) => json!({"elementId": to, "focus": 0, "gap": 4}),
                    None => Value::Null,
                },
            );
        }
        let with_text = arrow && rng.chance(35);
        members.push(elements.len());
        elements.push(Value::Object(m));
        if with_text {
            let mut t = common(&mut rng, &format!("{id}t"), "text", x, y, 40.0, 25.0);
            text_of(&mut rng, &mut t, Some(&id));
            elements.push(Value::Object(t));
        }
    }
    // Frames and groups: every member of a group lies in one frame.
    let mut frame_of: Vec<Option<String>> = Vec::new();
    for _ in &members {
        frame_of.push(if rng.chance(35) && !frames.is_empty() {
            Some(rng.pick(&frames).clone())
        } else {
            None
        });
    }
    let groups = rng.below(3);
    let mut group_of: Vec<Option<String>> = vec![None; members.len()];
    for gi in 0..groups {
        let size = 1 + rng.below(3);
        let frame = if rng.chance(30) && !frames.is_empty() {
            Some(rng.pick(&frames).clone())
        } else {
            None
        };
        for _ in 0..size {
            let i = rng.below(members.len());
            if group_of[i].is_none() {
                group_of[i] = Some(format!("group{gi}"));
                frame_of[i] = frame.clone();
            }
        }
    }
    for (i, at) in members.iter().enumerate() {
        let id = elements[*at]["id"].as_str().unwrap_or_default().to_owned();
        let set = |e: &mut Value| {
            e["frameId"] = json!(frame_of[i]);
            e["groupIds"] = match &group_of[i] {
                Some(g) => json!([g]),
                None => json!([]),
            };
        };
        set(&mut elements[*at]);
        // Its bound text follows it.
        if let Some(t) = elements.get_mut(*at + 1) {
            if t["containerId"].as_str() == Some(id.as_str()) {
                set(t);
            }
        }
    }
    for f in &frames {
        let (x, y, w, h) = place(&mut rng);
        let mut m = common(&mut rng, f, "frame", x, y, w + 200.0, h + 150.0);
        m.insert("strokeColor".into(), json!("#bbb"));
        m.insert("backgroundColor".into(), json!("transparent"));
        m.insert(
            "name".into(),
            if rng.chance(60) {
                json!(format!("Frame {f}"))
            } else {
                Value::Null
            },
        );
        let at = if rng.chance(50) {
            elements.len()
        } else {
            rng.below(elements.len() + 1)
        };
        // Not between an element and its bound text.
        let at = if elements
            .get(at)
            .is_some_and(|e| e.get("containerId").is_some_and(Value::is_string))
        {
            at + 1
        } else {
            at
        };
        elements.insert(at, Value::Object(m));
    }
    json!({
        "type": "excalidraw",
        "version": 2,
        "source": "https://excalidraw.com",
        "elements": elements,
        "appState": {"gridSize": 20, "viewBackgroundColor": "#ffffff"},
        "files": files,
    })
}
