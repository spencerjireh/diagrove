//! Generated diagrams.
//!
//! [`diagram`] writes a well-formed file of a chosen size for the benchmarks.
//! [`from_bytes`] decodes arbitrary bytes into a file that is valid XML but hostile
//! in content, so that fuzzing spends its time past the XML parser.
//!
//! Everything is written by this code; no upstream file or template is involved.

use std::fmt::Write as _;

const HEADER: &str = "<mxfile host=\"diagrove-robust\"><diagram id=\"p1\" name=\"Page-1\"><mxGraphModel dx=\"800\" dy=\"600\" grid=\"1\" gridSize=\"10\" page=\"1\" pageWidth=\"850\" pageHeight=\"1100\"><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>";
const FOOTER: &str = "</root></mxGraphModel></diagram></mxfile>\n";

const SHAPE_STYLES: &[&str] = &[
    "rounded=0;whiteSpace=wrap;html=1;",
    "rounded=1;whiteSpace=wrap;html=1;fillColor=#dae8fc;strokeColor=#6c8ebf;",
    "ellipse;whiteSpace=wrap;html=1;fillColor=#d5e8d4;strokeColor=#82b366;",
    "rhombus;whiteSpace=wrap;html=1;fillColor=#fff2cc;strokeColor=#d6b656;",
    "triangle;whiteSpace=wrap;html=1;",
    "shape=hexagon;perimeter=hexagonPerimeter2;whiteSpace=wrap;html=1;fixedSize=1;",
    "shape=cylinder3;whiteSpace=wrap;html=1;boundedLbl=1;backgroundOutline=1;size=15;",
    "shape=parallelogram;perimeter=parallelogramPerimeter;whiteSpace=wrap;html=1;fixedSize=1;",
    "rounded=1;whiteSpace=wrap;html=1;dashed=1;strokeWidth=2;fillColor=#f8cecc;strokeColor=#b85450;",
    "text;html=1;align=left;verticalAlign=top;whiteSpace=wrap;",
];

const LABELS: &[&str] = &[
    "Start",
    "Validate the request",
    "Is the order complete and paid for?",
    "Store",
    "Send a confirmation to the customer and update the ledger",
    "",
    "Queue",
    "Retry up to three times, then give up",
];

const EDGE_STYLES: &[&str] = &[
    "edgeStyle=orthogonalEdgeStyle;rounded=0;orthogonalLoop=1;jettySize=auto;html=1;",
    "html=1;",
    "edgeStyle=orthogonalEdgeStyle;rounded=1;html=1;endArrow=block;endFill=1;",
    "edgeStyle=elbowEdgeStyle;elbow=vertical;html=1;startArrow=oval;startFill=0;",
    "edgeStyle=entityRelationEdgeStyle;html=1;endArrow=open;",
    "edgeStyle=orthogonalEdgeStyle;html=1;dashed=1;exitX=1;exitY=0.5;exitDx=0;exitDy=0;entryX=0;entryY=0.5;entryDx=0;entryDy=0;",
    "edgeStyle=segmentEdgeStyle;html=1;endArrow=diamondThin;endFill=0;",
];

const PITCH_X: usize = 140;
const PITCH_Y: usize = 90;

/// Number of shapes and edges in [`diagram`]`(cells)`.
pub fn split(cells: usize) -> (usize, usize) {
    let shapes = (cells * 3).div_ceil(5).max(1).min(cells.max(1));
    (shapes, cells.saturating_sub(shapes))
}

/// A `.drawio` file with `cells` cells besides the root and the layer: about three
/// fifths shapes laid out on a square grid, each with a label, and two fifths edges
/// between neighbouring shapes in a mix of edge styles, some with labels and
/// waypoints. The same `cells` always gives the same bytes.
pub fn diagram(cells: usize) -> String {
    let (shapes, edges) = split(cells);
    let cols = ((shapes as f64).sqrt().ceil() as usize).max(1);
    let mut out = String::with_capacity(HEADER.len() + cells * 260);
    out.push_str(HEADER);
    for i in 0..shapes {
        let (col, row) = (i % cols, i / cols);
        let style = SHAPE_STYLES[i % SHAPE_STYLES.len()];
        let label = LABELS[(i * 7 + row) % LABELS.len()];
        let (w, h) = (80 + (i % 3) * 10, 40 + (i % 4) * 8);
        let _ = write!(
            out,
            "<mxCell id=\"s{i}\" value=\"{label}\" style=\"{style}\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" as=\"geometry\"/></mxCell>",
            x = 20 + col * PITCH_X,
            y = 20 + row * PITCH_Y,
        );
    }
    for i in 0..edges {
        // Alternate between the neighbour to the right, the one below, and a
        // diagonal one, so the routers see aligned and unaligned terminals.
        let source = i % shapes;
        let target = match i % 3 {
            0 => source + 1,
            1 => source + cols,
            _ => source + cols + 1,
        } % shapes;
        let style = EDGE_STYLES[i % EDGE_STYLES.len()];
        let label = if i % 4 == 0 { "yes" } else { "" };
        let _ = write!(
            out,
            "<mxCell id=\"e{i}\" value=\"{label}\" style=\"{style}\" edge=\"1\" parent=\"1\" source=\"s{source}\" target=\"s{target}\"><mxGeometry relative=\"1\" as=\"geometry\">"
        );
        if i % 5 == 0 {
            let (col, row) = (source % cols, source / cols);
            let _ = write!(
                out,
                "<Array as=\"points\"><mxPoint x=\"{}\" y=\"{}\"/></Array>",
                20 + col * PITCH_X + 110,
                20 + row * PITCH_Y + 75
            );
        }
        out.push_str("</mxGeometry></mxCell>");
    }
    out.push_str(FOOTER);
    out
}

/// Reads choices out of a byte string; yields zeros once it runs out.
struct Source<'a> {
    data: &'a [u8],
    at: usize,
}

impl Source<'_> {
    fn byte(&mut self) -> u8 {
        let b = self.data.get(self.at).copied().unwrap_or(0);
        self.at += 1;
        b
    }

    fn done(&self) -> bool {
        self.at >= self.data.len()
    }

    fn pick<'t>(&mut self, table: &[&'t str]) -> &'t str {
        table[usize::from(self.byte()) % table.len()]
    }

    fn chance(&mut self, one_in: u8) -> bool {
        self.byte() % one_in == 0
    }
}

/// Cell ids are drawn from a small pool so that duplicates, self references,
/// parent cycles and edges attached to edges all come up often.
const IDS: &[&str] = &["0", "1", "a", "b", "c", "d", "e", "f", "g", "h", "", "zz"];

const NUMBERS: &[&str] = &[
    "0",
    "-0",
    "1",
    "-1",
    "0.5",
    "10",
    "40",
    "80",
    "120",
    "200",
    "-40",
    "-200",
    "0.001",
    "1000",
    "20000",
    "1e5",
    "-1e5",
    "1e9",
    "1e15",
    "-1e15",
    "1e300",
    "1e308",
    "-1e308",
    "1.7976931348623157e308",
    "5e-324",
    "1e-320",
    "NaN",
    "Infinity",
    "-Infinity",
    "inf",
    "",
    " 12 ",
    "abc",
    "1e999",
    "0x10",
    "9007199254740993",
    "16384",
    "16383.5",
    "32768",
];

const STYLE_PARTS: &[&str] = &[
    "html=1",
    "rounded=1",
    "whiteSpace=wrap",
    "ellipse",
    "rhombus",
    "triangle",
    "swimlane",
    "text",
    "group",
    "image",
    "line",
    "shape=hexagon",
    "shape=cylinder3",
    "shape=parallelogram",
    "shape=rectangle",
    "shape=label",
    "shape=nope",
    "shape=",
    "edgeStyle=orthogonalEdgeStyle",
    "edgeStyle=segmentEdgeStyle",
    "edgeStyle=elbowEdgeStyle",
    "edgeStyle=sideToSideEdgeStyle",
    "edgeStyle=topToBottomEdgeStyle",
    "edgeStyle=entityRelationEdgeStyle",
    "edgeStyle=loopEdgeStyle",
    "edgeStyle=isometricEdgeStyle",
    "edgeStyle=none",
    "elbow=vertical",
    "elbow=horizontal",
    "curved=1",
    "orthogonal=1",
    "orthogonalLoop=1",
    "noEdgeStyle=1",
    "dashed=1",
    "fixDash=1",
    "flipH=1",
    "flipV=1",
    "fixedSize=1",
    "absoluteArcSize=1",
    "noLabel=1",
    "horizontal=0",
    "direction=south",
    "direction=west",
    "direction=north",
    "perimeter=ellipsePerimeter",
    "perimeter=rhombusPerimeter",
    "perimeter=rectanglePerimeter",
    "perimeter=none",
    "startArrow=classic",
    "startArrow=oval",
    "startArrow=diamondThin",
    "startArrow=none",
    "endArrow=block",
    "endArrow=open",
    "endArrow=openThin",
    "endArrow=nope",
    "startFill=0",
    "endFill=0",
    "align=left",
    "align=right",
    "verticalAlign=top",
    "verticalAlign=bottom",
    "labelBackgroundColor=#ffffff",
    "fillColor=none",
    "fillColor=#ff0000",
    "fillColor=default",
    "fillColor=light-dark(#000000,#ffffff)",
    "strokeColor=none",
    "strokeColor=#00f",
    "fontColor=#12345678",
    "fontFamily=Courier New",
    "fontFamily=Nope",
    "portConstraint=north",
    "portConstraint=eastwest",
    "sourcePortConstraint=south",
    "targetPortConstraint=west",
    "portConstraintRotation=1",
    "sourcePort=a",
    "targetPort=b",
    "",
    "=",
    "=1",
    "a=b=c",
];

/// Style keys that take a number; the value comes from [`NUMBERS`].
const NUMERIC_KEYS: &[&str] = &[
    "rotation",
    "strokeWidth",
    "arcSize",
    "size",
    "fontSize",
    "fontStyle",
    "opacity",
    "fillOpacity",
    "strokeOpacity",
    "textOpacity",
    "spacing",
    "spacingLeft",
    "spacingTop",
    "spacingRight",
    "spacingBottom",
    "perimeterSpacing",
    "sourcePerimeterSpacing",
    "targetPerimeterSpacing",
    "startSize",
    "endSize",
    "jettySize",
    "segment",
    "exitX",
    "exitY",
    "exitDx",
    "exitDy",
    "entryX",
    "entryY",
    "entryDx",
    "entryDy",
    "exitPerimeter",
    "entryPerimeter",
    "routingCenterX",
    "routingCenterY",
    "fixedPointSpacing",
    "dashPattern",
];

const DASH_PATTERNS: &[&str] = &[
    "3 3",
    "1 1",
    "0 0",
    "0",
    "-1 2",
    "1e-9 1e-9",
    "1e308 1",
    "NaN 1",
    "8 4 1 4",
    "5",
    "",
];

const LABEL_VALUES: &[&str] = &[
    "",
    "A",
    "Label",
    "two words",
    "a much longer label that has to wrap across several lines in a narrow box",
    "line one&#10;line two&#10;&#10;line four",
    "&lt;b&gt;bold&lt;/b&gt;&lt;br&gt;&lt;i&gt;italic&lt;/i&gt;",
    "&lt;div style=&quot;font-size: 1e9px&quot;&gt;big&lt;/div&gt;",
    "&lt;table&gt;&lt;tr&gt;&lt;td&gt;1&lt;/td&gt;&lt;/tr&gt;",
    "&lt;&lt;&lt;&gt;&amp;amp;&amp;#x0;&amp;nbsp;",
    "Zo&#235; na&#239;ve &#8364; &#26085;&#26412;&#35486; &#128512; &#8207;&#1513;&#1500;&#1493;&#1501;",
    "e&#769;&#769;&#769;&#769; &#8205;&#8205; &#65039;",
    "&#9;tab&#13;&#10;crlf",
    "supercalifragilisticexpialidociousandthensomemorewithoutanybreakatall",
    "   ",
];

fn style(src: &mut Source, out: &mut String) {
    let parts = src.byte() % 9;
    for _ in 0..parts {
        if src.chance(3) {
            let key = src.pick(NUMERIC_KEYS);
            let value = if key == "dashPattern" {
                src.pick(DASH_PATTERNS)
            } else {
                src.pick(NUMBERS)
            };
            let _ = write!(out, "{key}={value};");
        } else {
            out.push_str(src.pick(STYLE_PARTS));
            out.push(';');
        }
    }
}

fn point(src: &mut Source, role: Option<&str>, out: &mut String) {
    let _ = write!(
        out,
        "<mxPoint x=\"{}\" y=\"{}\"",
        src.pick(NUMBERS),
        src.pick(NUMBERS)
    );
    if let Some(role) = role {
        let _ = write!(out, " as=\"{role}\"");
    }
    out.push_str("/>");
}

fn geometry(src: &mut Source, out: &mut String) {
    out.push_str("<mxGeometry");
    for attr in ["x", "y", "width", "height"] {
        if !src.chance(5) {
            let _ = write!(out, " {attr}=\"{}\"", src.pick(NUMBERS));
        }
    }
    if src.chance(3) {
        out.push_str(" relative=\"1\"");
    }
    out.push_str(" as=\"geometry\">");
    if src.chance(3) {
        out.push_str("<Array as=\"points\">");
        for _ in 0..src.byte() % 6 {
            point(src, None, out);
        }
        out.push_str("</Array>");
    }
    for role in ["sourcePoint", "targetPoint", "offset"] {
        if src.chance(3) {
            point(src, Some(role), out);
        }
    }
    out.push_str("</mxGeometry>");
}

/// Decodes arbitrary bytes into a `.drawio` file that always parses as XML: up to 48
/// cells whose ids, parents, terminals, styles, numbers and labels are chosen by the
/// bytes from tables of awkward values. The first byte selects whether the root and
/// layer cells are written.
pub fn from_bytes(data: &[u8]) -> String {
    let mut src = Source { data, at: 0 };
    let mut out = String::new();
    let flags = src.byte();
    out.push_str("<mxfile><diagram id=\"p\" name=\"P\"><mxGraphModel");
    if flags & 8 != 0 {
        let _ = write!(
            out,
            " pageWidth=\"{}\" pageHeight=\"{}\" background=\"{}\"",
            src.pick(NUMBERS),
            src.pick(NUMBERS),
            src.pick(&["#ffffff", "none", "", "nope"])
        );
    }
    out.push_str("><root>");
    if flags & 1 == 0 {
        out.push_str("<mxCell id=\"0\"/>");
    }
    if flags & 2 == 0 {
        out.push_str("<mxCell id=\"1\" parent=\"0\"/>");
    }
    let mut cells = 0;
    while !src.done() && cells < 48 {
        cells += 1;
        let kind = src.byte();
        let wrapped = kind & 0x40 != 0;
        if wrapped {
            let _ = write!(
                out,
                "<UserObject label=\"{}\" id=\"{}\" link=\"x\">",
                src.pick(LABEL_VALUES),
                src.pick(IDS)
            );
            out.push_str("<mxCell");
        } else {
            let _ = write!(
                out,
                "<mxCell id=\"{}\" value=\"{}\"",
                src.pick(IDS),
                src.pick(LABEL_VALUES)
            );
        }
        // Most cells hang off the layer so that they are reachable and drawn.
        let parent = if src.chance(3) { src.pick(IDS) } else { "1" };
        let _ = write!(out, " parent=\"{parent}\"");
        match kind & 3 {
            0 | 1 => out.push_str(" vertex=\"1\""),
            2 => out.push_str(" edge=\"1\""),
            _ => {
                if kind & 4 != 0 {
                    out.push_str(" vertex=\"1\" edge=\"1\"");
                }
            }
        }
        if kind & 3 >= 2 || kind & 0x80 != 0 {
            for end in ["source", "target"] {
                if !src.chance(4) {
                    let _ = write!(out, " {end}=\"{}\"", src.pick(IDS));
                }
            }
        }
        if kind & 8 != 0 {
            out.push_str(" visible=\"0\"");
        }
        if kind & 0x10 != 0 {
            out.push_str(" collapsed=\"1\"");
        }
        out.push_str(" style=\"");
        style(&mut src, &mut out);
        out.push_str("\">");
        if !src.chance(8) {
            geometry(&mut src, &mut out);
        }
        out.push_str("</mxCell>");
        if wrapped {
            out.push_str("</UserObject>");
        }
    }
    out.push_str(FOOTER);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagram_has_the_requested_number_of_cells() {
        for cells in [1, 2, 10, 100, 1000] {
            let import = diagrove_compat_drawio::import_str(&diagram(cells)).unwrap();
            assert!(import.warnings.is_empty());
            // Plus the root and the layer.
            assert_eq!(import.document.pages[0].elements().len(), cells + 2);
            assert_eq!(split(cells).0 + split(cells).1, cells);
        }
        assert_eq!(diagram(100), diagram(100));
    }

    #[test]
    fn hostile_files_are_always_well_formed_xml() {
        let mut data = Vec::new();
        for i in 0..4000u32 {
            data.push((i.wrapping_mul(2_654_435_761) >> 13) as u8);
            if i % 37 == 0 {
                let text = from_bytes(&data);
                assert!(
                    diagrove_compat_drawio::import_str(&text).is_ok(),
                    "not importable: {text}"
                );
            }
        }
        assert!(diagrove_compat_drawio::import_str(&from_bytes(&[])).is_ok());
    }
}
