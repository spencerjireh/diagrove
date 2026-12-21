// Ported from jgraph/drawio src/main/webapp/js/grapheditor/Sidebar.js
// (addGeneralPalette, addUmlPalette, createVertexTemplateEntry,
// createEdgeTemplate) and src/main/webapp/js/diagramly/Editor.js
// (Editor.defaultTextStyle) at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.
//
// Upstream notice carried over from Sidebar.js:
// Copyright (c) 2006-2012, JGraph Ltd

//! The entries: names, search tags, default styles, labels and sizes as the
//! sidebar palettes of the upstream editor create them. Only code-defined
//! palette entries are here; nothing comes from stencil files.

use crate::{Category, Entry, Template};

/// Tags every connector of the General palette carries (`lineTags`).
macro_rules! line_tags {
    ($rest:literal) => {
        concat!(
            "line lines connector connectors connection connections arrow arrows ",
            $rest
        )
    };
}

/// Tags every class-diagram entry of the UML palette carries (`dt`).
macro_rules! uml_tags {
    ($rest:literal) => {
        concat!("uml static class ", $rest)
    };
}

/// The horizontal rule the UML class labels use (`hr`).
macro_rules! hr {
    () => {
        "<hr size=\"1\" style=\"border-style:solid;\"/>"
    };
}

/// `field` of the UML palette: one row of a class.
const UML_FIELD: &str = "text;strokeColor=none;fillColor=none;align=left;verticalAlign=top;spacingLeft=4;spacingRight=4;overflow=hidden;rotatable=0;points=[[0,0.5],[1,0.5]];portConstraint=eastwest;whiteSpace=wrap;html=1;";

/// The style of the HTML class boxes of the UML palette.
const UML_HTML_BOX: &str = "verticalAlign=top;align=left;overflow=fill;html=1;whiteSpace=wrap;";

// One argument per column of the table below.
#[allow(clippy::too_many_arguments)]
const fn shape(
    id: &'static str,
    name: &'static str,
    category: Category,
    keywords: &'static str,
    style: &'static str,
    width: f64,
    height: f64,
    label: &'static str,
) -> Entry {
    Entry {
        id,
        name,
        category,
        keywords,
        style,
        label,
        width,
        height,
        template: Template::Shape,
    }
}

/// `createEdgeTemplate`: from the bottom left to the top right of the size.
// One argument per column of the table below.
#[allow(clippy::too_many_arguments)]
const fn edge(
    id: &'static str,
    name: &'static str,
    category: Category,
    keywords: &'static str,
    style: &'static str,
    width: f64,
    height: f64,
    label: &'static str,
) -> Entry {
    Entry {
        id,
        name,
        category,
        keywords,
        style,
        label,
        width,
        height,
        template: Template::Edge {
            source: (0.0, height),
            target: (width, 0.0),
            label_at: (0.0, 0.0),
            sized: true,
        },
    }
}

/// An edge an entry builds by hand: its geometry has no size, the end points
/// and the label position are given.
// One argument per column of the table below.
#[allow(clippy::too_many_arguments)]
const fn drawn_edge(
    id: &'static str,
    name: &'static str,
    keywords: &'static str,
    style: &'static str,
    source: (f64, f64),
    target: (f64, f64),
    label_at: (f64, f64),
    label: &'static str,
) -> Entry {
    Entry {
        id,
        name,
        category: Category::Uml,
        keywords,
        style,
        label,
        width: if source.0 > target.0 {
            source.0
        } else {
            target.0
        },
        height: 0.0,
        template: Template::Edge {
            source,
            target,
            label_at,
            sized: false,
        },
    }
}

use Category::{General, Uml};

pub(crate) const ENTRIES: &[Entry] = &[
    // General palette, in its order.
    shape("general.rectangle", "Rectangle", General, "rect rectangle box", "rounded=0;whiteSpace=wrap;html=1;", 120.0, 60.0, ""),
    shape("general.rounded-rectangle", "Rounded Rectangle", General, "rounded rect rectangle box", "rounded=1;whiteSpace=wrap;html=1;roundedPerimeter=1;", 120.0, 60.0, ""),
    shape("general.text", "Text", General, "text textbox textarea label", "text;html=1;whiteSpace=wrap;strokeColor=none;fillColor=none;align=center;verticalAlign=middle;rounded=0;", 60.0, 30.0, "Text"),
    shape("general.textbox", "Textbox", General, "text textbox textarea", "text;html=1;whiteSpace=wrap;overflow=hidden;rounded=0;", 180.0, 120.0, "<h1 style=\"margin-top: 0px;\">Heading</h1><p>Lorem ipsum dolor sit amet, consectetur adipisicing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua.</p>"),
    shape("general.ellipse", "Ellipse", General, "oval ellipse state", "ellipse;whiteSpace=wrap;html=1;shapeInside=1;", 120.0, 80.0, ""),
    shape("general.square", "Square", General, "square", "whiteSpace=wrap;html=1;aspect=fixed;", 80.0, 80.0, ""),
    shape("general.circle", "Circle", General, "circle", "ellipse;whiteSpace=wrap;html=1;shapeInside=1;aspect=fixed;", 80.0, 80.0, ""),
    shape("general.diamond", "Diamond", General, "diamond rhombus if condition decision conditional question test", "rhombus;whiteSpace=wrap;html=1;shapeInside=1;", 80.0, 80.0, ""),
    shape("general.parallelogram", "Parallelogram", General, "", "shape=parallelogram;perimeter=parallelogramPerimeter;whiteSpace=wrap;html=1;shapeInside=1;fixedSize=1;", 120.0, 60.0, ""),
    shape("general.hexagon", "Hexagon", General, "hexagon preparation", "shape=hexagon;perimeter=hexagonPerimeter2;whiteSpace=wrap;html=1;shapeInside=1;fixedSize=1;", 120.0, 80.0, ""),
    shape("general.triangle", "Triangle", General, "triangle logic inverter buffer", "triangle;whiteSpace=wrap;html=1;shapeInside=1;", 60.0, 80.0, ""),
    shape("general.cylinder", "Cylinder", General, "cylinder data database", "shape=cylinder3;whiteSpace=wrap;html=1;boundedLbl=1;backgroundOutline=1;size=15;", 60.0, 80.0, ""),
    shape("general.list-item", "List Item", General, "list item entry value group erd table", "text;strokeColor=none;fillColor=none;align=left;verticalAlign=middle;spacingLeft=4;spacingRight=4;overflow=hidden;points=[[0,0.5],[1,0.5]];portConstraint=eastwest;rotatable=0;whiteSpace=wrap;html=1;", 80.0, 30.0, "List Item"),
    edge("general.dashed-line", "Dashed Line", General, line_tags!("dashed undirected no"), "endArrow=none;dashed=1;html=1;", 50.0, 50.0, ""),
    edge("general.dotted-line", "Dotted Line", General, line_tags!("dotted undirected no"), "endArrow=none;dashed=1;html=1;dashPattern=1 3;strokeWidth=2;", 50.0, 50.0, ""),
    edge("general.line", "Line", General, line_tags!("simple undirected plain blank no"), "endArrow=none;html=1;", 50.0, 50.0, ""),
    edge("general.bidirectional-connector", "Bidirectional Connector", General, line_tags!("bidirectional"), "endArrow=classic;startArrow=classic;html=1;", 50.0, 50.0, ""),
    edge("general.directional-connector", "Directional Connector", General, line_tags!("directional directed"), "endArrow=classic;html=1;", 50.0, 50.0, ""),
    // UML palette, in its order.
    shape("uml.object", "Object", Uml, uml_tags!("object instance"), "html=1;whiteSpace=wrap;", 110.0, 50.0, "Object"),
    shape("uml.interface", "Interface", Uml, uml_tags!("interface object instance annotated annotation"), "html=1;whiteSpace=wrap;", 110.0, 50.0, "&laquo;interface&raquo;<br><b>Name</b>"),
    shape("uml.item", "Item 1", Uml, uml_tags!("item member method function variable field attribute label"), UML_FIELD, 100.0, 26.0, "+ item: attribute"),
    shape("uml.spacer", "Spacer", Uml, uml_tags!("spacer space gap separator"), "text;strokeColor=none;fillColor=none;align=left;verticalAlign=middle;spacingTop=-1;spacingLeft=4;spacingRight=4;rotatable=0;labelPosition=right;points=[];portConstraint=eastwest;", 20.0, 14.0, ""),
    shape("uml.title", "Title", Uml, uml_tags!("title label"), "text;align=center;fontStyle=1;verticalAlign=middle;spacingLeft=3;spacingRight=3;strokeColor=none;rotatable=0;points=[[0,0.5],[1,0.5]];portConstraint=eastwest;html=1;", 80.0, 26.0, "Title"),
    shape("uml.object-2", "Object", Uml, uml_tags!("object instance"), UML_HTML_BOX, 160.0, 90.0, concat!("<p style=\"margin:0px;margin-top:4px;text-align:center;text-decoration:underline;\"><b>Object:Type</b></p>", hr!(), "<p style=\"margin:0px;margin-left:8px;\">field1 = value1<br/>field2 = value2<br>field3 = value3</p>")),
    shape("uml.entity", "Entity", Uml, "er entity table", UML_HTML_BOX, 180.0, 90.0, "<div style=\"box-sizing:border-box;width:100%;background:#e4e4e4;padding:2px;\">Tablename</div><table style=\"width:100%;font-size:1em;\" cellpadding=\"2\" cellspacing=\"0\"><tr><td>PK</td><td>uniqueId</td></tr><tr><td>FK1</td><td>foreignKey</td></tr><tr><td></td><td>fieldname</td></tr></table>"),
    shape("uml.class-3", "Class 3", Uml, uml_tags!("object instance"), UML_HTML_BOX, 140.0, 60.0, concat!("<p style=\"margin:0px;margin-top:4px;text-align:center;\"><b>Class</b></p>", hr!(), "<div style=\"height:2px;\"></div>")),
    shape("uml.class-4", "Class 4", Uml, uml_tags!("object instance"), UML_HTML_BOX, 140.0, 60.0, concat!("<p style=\"margin:0px;margin-top:4px;text-align:center;\"><b>Class</b></p>", hr!(), "<div style=\"height:2px;\"></div>", hr!(), "<div style=\"height:2px;\"></div>")),
    shape("uml.class-5", "Class 5", Uml, uml_tags!("object instance"), UML_HTML_BOX, 160.0, 90.0, concat!("<p style=\"margin:0px;margin-top:4px;text-align:center;\"><b>Class</b></p>", hr!(), "<p style=\"margin:0px;margin-left:4px;\">+ field: Type</p>", hr!(), "<p style=\"margin:0px;margin-left:4px;\">+ method(): Type</p>")),
    shape("uml.interface-2", "Interface 2", Uml, uml_tags!("object instance"), UML_HTML_BOX, 190.0, 140.0, concat!("<p style=\"margin:0px;margin-top:4px;text-align:center;\"><i>&lt;&lt;Interface&gt;&gt;</i><br/><b>Interface</b></p>", hr!(), "<p style=\"margin:0px;margin-left:4px;\">+ field1: Type<br/>+ field2: Type</p>", hr!(), "<p style=\"margin:0px;margin-left:4px;\">+ method1(Type): Type<br/>+ method2(Type, Type): Type</p>")),
    shape("uml.use-case", "Use Case", Uml, "uml use case usecase", "ellipse;whiteSpace=wrap;html=1;", 140.0, 70.0, "Use Case"),
    shape("uml.activation-bar", "Activation Bar", Uml, "uml sequence activation bar", "html=1;points=[[0,0,0,0,5],[0,1,0,0,-5],[1,0,0,0,5],[1,1,0,0,-5]];perimeter=orthogonalPerimeter;outlineConnect=0;targetShapes=umlLifeline;portConstraint=eastwest;newEdgeStyle={\"edgeStyle\":\"sequenceEdgeStyle\",\"libavoidRouting\":0,\"curved\":0,\"rounded\":0};", 10.0, 80.0, ""),
    drawn_edge("uml.aggregation", "Aggregation 1", "uml aggregation", "endArrow=open;html=1;endSize=12;startArrow=diamondThin;startSize=14;startFill=0;edgeStyle=orthogonalEdgeStyle;align=left;verticalAlign=bottom;", (0.0, 0.0), (160.0, 0.0), (-1.0, 3.0), "1"),
    drawn_edge("uml.composition", "Composition 1", "uml composition", "endArrow=open;html=1;endSize=12;startArrow=diamondThin;startSize=14;startFill=1;edgeStyle=orthogonalEdgeStyle;align=left;verticalAlign=bottom;", (0.0, 0.0), (160.0, 0.0), (-1.0, 3.0), "1"),
    edge("uml.dependency", "Dependency", Uml, "uml dependency use", "endArrow=open;endSize=12;dashed=1;html=1;", 160.0, 0.0, "Use"),
    edge("uml.generalization", "Generalization", Uml, "uml generalization extend", "endArrow=block;endSize=16;endFill=0;html=1;", 160.0, 0.0, "Extends"),
    edge("uml.association", "Association 2", Uml, "uml association", "endArrow=block;startArrow=block;endFill=1;startFill=1;html=1;", 160.0, 0.0, ""),
    edge("uml.implementation", "Implementation", Uml, "uml realization implementation", "endArrow=block;dashed=1;endFill=0;endSize=12;html=1;", 160.0, 0.0, ""),
    edge("uml.aggregation-2", "Aggregation 2", Uml, "uml aggregation", "endArrow=diamondThin;endFill=0;endSize=24;html=1;", 160.0, 0.0, ""),
    edge("uml.composition-2", "Composition 2", Uml, "uml composition", "endArrow=diamondThin;endFill=1;endSize=24;html=1;", 160.0, 0.0, ""),
];
