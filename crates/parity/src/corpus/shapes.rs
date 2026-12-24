//! Unit files for the vertex shapes, containers, image cells and perimeters.
//! Everything here is authored for Diagrove: the styles are written by hand and
//! the pictures were drawn for this corpus (bands with a disc, a triangle).

use std::fmt::Write as _;

use super::{escape, File};

const PNG: &str = "data:image/png,iVBORw0KGgoAAAANSUhEUgAAACAAAAAYCAIAAAAUMWhjAAAAj0lEQVR42mO0sbFhoCVgYWBgmLfmAI1MTwpxYGKgMRi1gKhIJhJMWnYYzs6LsqWmBchGI4sQYw0LAwPDb4YbeFRMX/Yaj8WZUaKDO5LxOJ9IBaP5gFILCCaSgU9FLAwMDMrPfuBR0ePAW3LgMy4pBrx6ic3JPQ68DAwMyNZARKhcFhFv6Gg+GFwWMNK62QIAhbsl2AgOTPIAAAAASUVORK5CYII=";
const JPEG: &str = "data:image/jpeg,/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAUDBAQEAwUEBAQFBQUGBwwIBwcHBw8LCwkMEQ8SEhEPERETFhwXExQaFRERGCEYGh0dHx8fExciJCIeJBweHx7/2wBDAQUFBQcGBw4ICA4eFBEUHh4eHh4eHh4eHh4eHh4eHh4eHh4eHh4eHh4eHh4eHh4eHh4eHh4eHh4eHh4eHh4eHh7/wAARCAAYACADASIAAhEBAxEB/8QAHwAAAQUBAQEBAQEAAAAAAAAAAAECAwQFBgcICQoL/8QAtRAAAgEDAwIEAwUFBAQAAAF9AQIDAAQRBRIhMUEGE1FhByJxFDKBkaEII0KxwRVS0fAkM2JyggkKFhcYGRolJicoKSo0NTY3ODk6Q0RFRkdISUpTVFVWV1hZWmNkZWZnaGlqc3R1dnd4eXqDhIWGh4iJipKTlJWWl5iZmqKjpKWmp6ipqrKztLW2t7i5usLDxMXGx8jJytLT1NXW19jZ2uHi4+Tl5ufo6erx8vP09fb3+Pn6/8QAHwEAAwEBAQEBAQEBAQAAAAAAAAECAwQFBgcICQoL/8QAtREAAgECBAQDBAcFBAQAAQJ3AAECAxEEBSExBhJBUQdhcRMiMoEIFEKRobHBCSMzUvAVYnLRChYkNOEl8RcYGRomJygpKjU2Nzg5OkNERUZHSElKU1RVVldYWVpjZGVmZ2hpanN0dXZ3eHl6goOEhYaHiImKkpOUlZaXmJmaoqOkpaanqKmqsrO0tba3uLm6wsPExcbHyMnK0tPU1dbX2Nna4uPk5ebn6Onq8vP09fb3+Pn6/9oADAMBAAIRAxEAPwD2P4deC/B118PvDl1deE9Bnnm0q1kllk06JndjEpLElckk8kmtDWPDfw10iATal4Z8MW6n7obTYSzcgHChcnGRnA4qb4Z/8k48Mf8AYItP/RKVwHxW+1f8JdJ9o/1fkp9n6fcxz0/2t/Xn8MV24KUcRU5GrHn1qjgro7nR/Dfw11eAzab4Z8MXCj7wXTYQy8kDKlcjODjI5rP+Ivgvwda/D7xHdWvhPQYJ4dKupIpY9OiV0YRMQwIXIIPIIrlvhT9q/wCEuj+z/wCr8l/tHT7mOOv+1s6c/hmu/wDiZ/yTjxP/ANgi7/8ARL08bKOHqezSuFGo5q7Ob+H/AIw8JWvgPw9bXPinQ4Z4tLtkkjk1CJWRhEoKkFsgg8Yq/qviP4d6pCIdQ8SeG51H3S2oxBl5B4YNkdB0NFFeUk4yunZn0ntOaHLJJoNK8R/DvS4TDp/iTw3Ap+8V1GIs3JPLFsnqepqh8QPGHhK68B+Iba28U6HNPLpdykcceoRMzsYmAUANkknjFFFDTlK7d2HteWHLFJI//9k=";
const PNG_ALPHA: &str = "data:image/png,iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAYAAAAf8/9hAAAAWklEQVR42mNgoDXYERLwH588EzGa8RnCRKkLmYh1Oi5X0MYFuGzDJk6xCxhx2eI+r2YhsvjOpJZ4GNtjzQZG2oQBoUSDTR31woBY25GBx5oNjNRxATm2Uw0AAHQRI6bFtYr6AAAAAElFTkSuQmCC";
const SVG: &str = "data:image/svg+xml,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSI0MCIgaGVpZ2h0PSIyMCIgdmlld0JveD0iMCAwIDQwIDIwIj48cmVjdCB3aWR0aD0iNDAiIGhlaWdodD0iMjAiIGZpbGw9IiNmZmYyY2MiLz48Y2lyY2xlIGN4PSIxMCIgY3k9IjEwIiByPSI2IiBmaWxsPSIjYjg1NDUwIi8+PHJlY3QgeD0iMjIiIHk9IjQiIHdpZHRoPSIxMiIgaGVpZ2h0PSIxMiIgZmlsbD0iIzZjOGViZiIvPjwvc3ZnPg==";

fn one(style: &str, w: f64, h: f64) -> String {
    let mut f = File::new();
    f.shape("", style, 40.0, 40.0, w, h);
    f.finish()
}

/// Cells of the given sizes in a row, 40 apart.
fn several(cells: &[(&str, f64, f64)]) -> String {
    let mut f = File::new();
    let mut x = 40.0;
    for (style, w, h) in cells {
        f.shape("", style, x, 40.0, *w, *h);
        x += w + 40.0;
    }
    f.finish()
}

/// A cell with extra `mxCell` attributes (`collapsed="1"`) and optional
/// alternate bounds.
#[allow(clippy::too_many_arguments)]
fn cell_with(
    f: &mut File,
    parent: &str,
    label: &str,
    style: &str,
    attrs: &str,
    (x, y, w, h): (f64, f64, f64, f64),
    alternate: Option<(f64, f64, f64, f64)>,
) -> String {
    let id = f.id();
    let alt = alternate.map_or(String::new(), |(ax, ay, aw, ah)| {
        format!("<mxRectangle x=\"{ax}\" y=\"{ay}\" width=\"{aw}\" height=\"{ah}\" as=\"alternateBounds\"/>")
    });
    let _ = write!(
        f.cells,
        "<mxCell id=\"{id}\" value=\"{}\" style=\"{}\" vertex=\"1\" {attrs} parent=\"{parent}\"><mxGeometry x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" as=\"geometry\">{alt}</mxGeometry></mxCell>",
        escape(label),
        escape(style)
    );
    id
}

/// An edge from a free point to a cell, without arrowheads.
fn edge_into(f: &mut File, from: (f64, f64), target: &str) {
    let id = f.id();
    let _ = write!(
        f.cells,
        "<mxCell id=\"{id}\" style=\"html=1;endArrow=none;\" edge=\"1\" parent=\"1\" target=\"{target}\"><mxGeometry relative=\"1\" as=\"geometry\"><mxPoint x=\"{}\" y=\"{}\" as=\"sourcePoint\"/></mxGeometry></mxCell>",
        from.0, from.1
    );
}

/// A cell in the middle with lines running into it from eight points around it,
/// so that each ends where the cell's perimeter says.
fn perimeter(style: &str, w: f64, h: f64) -> String {
    let mut f = File::new();
    let (cx, cy) = (220.0, 200.0);
    let target = f.shape("", style, cx - w / 2.0, cy - h / 2.0, w, h);
    for from in [
        (40.0, 40.0),
        (230.0, 20.0),
        (400.0, 60.0),
        (420.0, 190.0),
        (390.0, 360.0),
        (200.0, 380.0),
        (50.0, 340.0),
        (20.0, 215.0),
        (120.0, 30.0),
        (330.0, 375.0),
    ] {
        edge_into(&mut f, from, &target);
    }
    f.finish()
}

const CELL: &str = "shape=partialRectangle;html=1;whiteSpace=wrap;connectable=0;strokeColor=inherit;overflow=hidden;fillColor=none;top=0;left=0;bottom=0;right=0;pointerEvents=1;";
const ROW: &str = "shape=tableRow;horizontal=0;startSize=0;swimlaneHead=0;swimlaneBody=0;strokeColor=inherit;top=0;left=0;bottom=0;right=0;collapsible=0;dropTarget=0;fillColor=none;points=[[0,0.5],[1,0.5]];portConstraint=eastwest;";

/// A table of `rows` by `cols` cells of 60 by 30 under a title of `start`.
/// `cell_style` gives the style of the cell at a row and column.
fn table(
    table_style: &str,
    start: f64,
    rows: usize,
    cols: usize,
    cell_style: &dyn Fn(usize, usize) -> String,
) -> String {
    let mut f = File::new();
    let (cw, ch) = (60.0, 30.0);
    let t = f.shape(
        "",
        table_style,
        40.0,
        40.0,
        cw * cols as f64,
        start + ch * rows as f64,
    );
    for r in 0..rows {
        let row = f.shape_in(
            &t,
            "",
            ROW,
            0.0,
            start + ch * r as f64,
            cw * cols as f64,
            ch,
        );
        for c in 0..cols {
            f.shape_in(&row, "", &cell_style(r, c), cw * c as f64, 0.0, cw, ch);
        }
    }
    f.finish()
}

pub(super) fn files() -> Vec<(&'static str, String)> {
    let b = "whiteSpace=wrap;html=1;";
    let s = |shape: &str| format!("shape={shape};whiteSpace=wrap;html=1;");
    let mut out: Vec<(&'static str, String)> = vec![
        // General shapes, one file each.
        ("shape-cloud", one("ellipse;shape=cloud;whiteSpace=wrap;html=1;", 120.0, 80.0)),
        ("shape-document", one("shape=document;whiteSpace=wrap;html=1;boundedLbl=1;", 120.0, 80.0)),
        ("shape-document-size", several(&[
            ("shape=document;whiteSpace=wrap;html=1;size=0.5;", 100.0, 80.0),
            ("shape=document;whiteSpace=wrap;html=1;size=0.1;", 100.0, 60.0),
        ])),
        ("shape-note", several(&[
            ("shape=note;whiteSpace=wrap;html=1;backgroundOutline=1;darkOpacity=0.05;", 80.0, 100.0),
            ("shape=note;whiteSpace=wrap;html=1;size=14;", 100.0, 60.0),
        ])),
        ("shape-note2", one("shape=note2;boundedLbl=1;whiteSpace=wrap;html=1;size=25;verticalAlign=top;align=center;", 120.0, 60.0)),
        ("shape-trapezoid", several(&[
            ("shape=trapezoid;perimeter=trapezoidPerimeter;whiteSpace=wrap;html=1;fixedSize=1;", 120.0, 60.0),
            ("shape=trapezoid;perimeter=trapezoidPerimeter;whiteSpace=wrap;html=1;size=0.3;", 120.0, 60.0),
        ])),
        ("shape-step", several(&[
            ("shape=step;perimeter=stepPerimeter;whiteSpace=wrap;html=1;fixedSize=1;", 120.0, 80.0),
            ("shape=step;perimeter=stepPerimeter;whiteSpace=wrap;html=1;size=0.4;", 100.0, 40.0),
        ])),
        ("shape-cube", several(&[
            ("shape=cube;whiteSpace=wrap;html=1;boundedLbl=1;backgroundOutline=1;darkOpacity=0.05;darkOpacity2=0.1;", 120.0, 80.0),
            ("shape=cube;whiteSpace=wrap;html=1;size=10;fillColor=#dae8fc;strokeColor=#6c8ebf;", 80.0, 80.0),
        ])),
        ("shape-process", several(&[
            ("shape=process;whiteSpace=wrap;html=1;backgroundOutline=1;", 120.0, 60.0),
            ("shape=process;whiteSpace=wrap;html=1;size=0.25;rounded=1;", 120.0, 60.0),
        ])),
        ("shape-callout", several(&[
            ("shape=callout;whiteSpace=wrap;html=1;perimeter=calloutPerimeter;", 120.0, 80.0),
            ("shape=callout;whiteSpace=wrap;html=1;perimeter=calloutPerimeter;size=20;position=0.2;position2=0.8;base=30;", 140.0, 80.0),
        ])),
        ("shape-line", {
            let mut f = File::new();
            f.shape("", "line;strokeWidth=2;html=1;", 40.0, 40.0, 160.0, 10.0);
            f.shape("", "line;strokeWidth=1;html=1;direction=south;", 240.0, 20.0, 10.0, 100.0);
            f.shape("", "line;strokeWidth=4;html=1;dashed=1;strokeColor=#b85450;", 40.0, 80.0, 160.0, 20.0);
            f.finish()
        }),
        ("shape-uml-actor", one("shape=umlActor;verticalLabelPosition=bottom;verticalAlign=top;html=1;outlineConnect=0;", 30.0, 60.0)),
        ("shape-uml-lifeline", several(&[
            ("shape=umlLifeline;perimeter=lifelinePerimeter;whiteSpace=wrap;html=1;container=1;dropTarget=0;collapsible=0;recursiveResize=0;outlineConnect=0;portConstraint=eastwest;", 100.0, 200.0),
            ("shape=umlLifeline;perimeter=lifelinePerimeter;whiteSpace=wrap;html=1;container=1;size=60;", 80.0, 200.0),
        ])),
        ("shape-uml-frame", several(&[
            ("shape=umlFrame;whiteSpace=wrap;html=1;pointerEvents=0;", 240.0, 160.0),
            ("shape=umlFrame;whiteSpace=wrap;html=1;width=90;height=40;", 160.0, 120.0),
        ])),
        ("shape-internal-storage", several(&[
            ("shape=internalStorage;whiteSpace=wrap;html=1;backgroundOutline=1;", 80.0, 80.0),
            ("shape=internalStorage;whiteSpace=wrap;html=1;dx=30;dy=10;rounded=1;", 120.0, 80.0),
        ])),
        ("shape-folder", several(&[
            ("shape=folder;fontStyle=1;spacingTop=10;tabWidth=40;tabHeight=14;tabPosition=left;html=1;whiteSpace=wrap;", 100.0, 70.0),
            ("shape=folder;tabWidth=50;tabHeight=20;tabPosition=right;html=1;whiteSpace=wrap;", 120.0, 80.0),
        ])),
        ("shape-data-storage", several(&[
            ("shape=dataStorage;whiteSpace=wrap;html=1;fixedSize=1;", 100.0, 80.0),
            ("shape=dataStorage;whiteSpace=wrap;html=1;size=0.2;", 100.0, 60.0),
        ])),
        ("shape-ext", several(&[
            ("shape=ext;double=1;rounded=0;whiteSpace=wrap;html=1;", 120.0, 80.0),
            ("shape=ext;double=1;rounded=1;whiteSpace=wrap;html=1;", 120.0, 80.0),
            ("shape=ext;rounded=1;whiteSpace=wrap;html=1;", 100.0, 60.0),
        ])),
        ("shape-card", several(&[
            ("shape=card;whiteSpace=wrap;html=1;", 80.0, 100.0),
            ("shape=card;whiteSpace=wrap;html=1;size=12;", 100.0, 60.0),
        ])),
        ("shape-tape", several(&[
            ("shape=tape;whiteSpace=wrap;html=1;", 120.0, 100.0),
            ("shape=tape;whiteSpace=wrap;html=1;size=0.2;", 120.0, 60.0),
        ])),
        ("shape-delay", one(&s("delay"), 80.0, 40.0)),
        ("shape-display", several(&[
            ("shape=display;whiteSpace=wrap;html=1;", 80.0, 40.0),
            ("shape=display;whiteSpace=wrap;html=1;size=0.4;", 120.0, 60.0),
        ])),
        ("shape-manual-input", several(&[
            ("shape=manualInput;whiteSpace=wrap;html=1;", 80.0, 80.0),
            ("shape=manualInput;whiteSpace=wrap;html=1;size=14;", 120.0, 60.0),
        ])),
        ("shape-off-page-connector", several(&[
            ("shape=offPageConnector;whiteSpace=wrap;html=1;", 80.0, 80.0),
            ("shape=offPageConnector;whiteSpace=wrap;html=1;size=0.2;", 60.0, 60.0),
        ])),
        ("shape-or-xor", several(&[
            ("shape=or;whiteSpace=wrap;html=1;", 60.0, 80.0),
            ("shape=xor;whiteSpace=wrap;html=1;", 60.0, 80.0),
        ])),
        ("shape-marked-ellipses", several(&[
            ("shape=sumEllipse;perimeter=ellipsePerimeter;whiteSpace=wrap;html=1;backgroundOutline=1;", 80.0, 80.0),
            ("shape=orEllipse;perimeter=ellipsePerimeter;whiteSpace=wrap;html=1;backgroundOutline=1;", 80.0, 80.0),
            ("shape=lineEllipse;perimeter=ellipsePerimeter;whiteSpace=wrap;html=1;backgroundOutline=1;", 80.0, 80.0),
            ("shape=lineEllipse;line=vertical;perimeter=ellipsePerimeter;whiteSpace=wrap;html=1;backgroundOutline=1;", 80.0, 60.0),
        ])),
        ("shape-double-ellipse", several(&[
            ("ellipse;shape=doubleEllipse;whiteSpace=wrap;html=1;", 100.0, 60.0),
            ("ellipse;shape=doubleEllipse;whiteSpace=wrap;html=1;aspect=fixed;margin=6;", 80.0, 80.0),
        ])),
        ("shape-cylinder-variants", several(&[
            ("shape=cylinder3;whiteSpace=wrap;html=1;boundedLbl=1;backgroundOutline=1;size=15;lid=0;", 60.0, 80.0),
            ("shape=cylinder3;whiteSpace=wrap;html=1;size=8;", 100.0, 60.0),
            ("shape=cylinder;whiteSpace=wrap;html=1;boundedLbl=1;backgroundOutline=1;", 60.0, 80.0),
            ("shape=cylinder2;whiteSpace=wrap;html=1;boundedLbl=1;backgroundOutline=1;size=15;", 60.0, 80.0),
            ("shape=datastore;whiteSpace=wrap;html=1;", 60.0, 60.0),
        ])),
        ("shape-block-arrows", several(&[
            ("shape=singleArrow;whiteSpace=wrap;html=1;", 100.0, 60.0),
            ("shape=doubleArrow;whiteSpace=wrap;html=1;", 100.0, 60.0),
            ("shape=singleArrow;whiteSpace=wrap;html=1;arrowWidth=0.4;arrowSize=0.4;", 80.0, 80.0),
            ("shape=singleArrow;direction=south;whiteSpace=wrap;html=1;", 60.0, 100.0),
        ])),
        ("shape-edge-shape-on-vertex", several(&[
            (b, 80.0, 40.0),
            ("shape=flexArrow;whiteSpace=wrap;html=1;fillColor=#dae8fc;", 80.0, 40.0),
            (b, 80.0, 40.0),
        ])),
        ("shape-unknown-name", several(&[
            ("shape=rect;whiteSpace=wrap;html=1;fillColor=#d5e8d4;", 80.0, 40.0),
            ("shape=label;whiteSpace=wrap;html=1;rounded=1;", 80.0, 40.0),
        ])),
        ("shape-message", several(&[
            ("shape=message;html=1;html=1;outlineConnect=0;labelPosition=center;verticalLabelPosition=bottom;align=center;verticalAlign=top;", 60.0, 40.0),
            ("shape=message;html=1;fillColor=#fff2cc;strokeColor=#d6b656;", 100.0, 80.0),
        ])),
        ("shape-module-component", several(&[
            ("shape=module;align=left;spacingLeft=20;align=center;verticalAlign=top;whiteSpace=wrap;html=1;", 100.0, 50.0),
            ("shape=component;align=left;spacingLeft=36;rounded=0;whiteSpace=wrap;html=1;", 120.0, 60.0),
            ("shape=module;jettyWidth=30;jettyHeight=8;whiteSpace=wrap;html=1;", 100.0, 80.0),
        ])),
        ("shape-loop-limit", several(&[
            ("shape=loopLimit;whiteSpace=wrap;html=1;", 100.0, 80.0),
            ("shape=loopLimit;whiteSpace=wrap;html=1;size=10;", 100.0, 40.0),
        ])),
        ("shape-cross-plus", several(&[
            ("shape=cross;whiteSpace=wrap;html=1;", 80.0, 80.0),
            ("shape=cross;whiteSpace=wrap;html=1;size=0.4;", 80.0, 60.0),
            ("shape=plus;whiteSpace=wrap;html=1;", 60.0, 60.0),
        ])),
        ("shape-corner-tee", several(&[
            ("shape=corner;whiteSpace=wrap;html=1;", 80.0, 80.0),
            ("shape=corner;whiteSpace=wrap;html=1;dx=30;dy=10;", 80.0, 60.0),
            ("shape=tee;whiteSpace=wrap;html=1;", 80.0, 80.0),
            ("shape=tee;whiteSpace=wrap;html=1;dx=30;dy=10;", 80.0, 60.0),
        ])),
        ("shape-crossbar-bracket", several(&[
            ("shape=crossbar;whiteSpace=wrap;html=1;rounded=1;", 120.0, 20.0),
            ("shape=curlyBracket;whiteSpace=wrap;html=1;rounded=1;", 20.0, 120.0),
            ("shape=curlyBracket;whiteSpace=wrap;html=1;rounded=1;flipH=1;size=0.3;", 40.0, 100.0),
        ])),
        ("shape-states-waypoint", several(&[
            ("ellipse;html=1;shape=endState;fillColor=#dae8fc;strokeColor=#6c8ebf;", 40.0, 40.0),
            ("ellipse;html=1;shape=startState;fillColor=#dae8fc;strokeColor=#6c8ebf;", 40.0, 40.0),
            ("shape=waypoint;sketch=0;size=6;pointerEvents=1;points=[];fillColor=none;resizable=0;rotatable=0;perimeter=centerPerimeter;snapToPoint=1;", 40.0, 40.0),
        ])),
        ("shape-uml-symbols", several(&[
            ("shape=umlBoundary;whiteSpace=wrap;html=1;", 100.0, 80.0),
            ("ellipse;shape=umlEntity;whiteSpace=wrap;html=1;", 80.0, 80.0),
            ("ellipse;shape=umlControl;whiteSpace=wrap;html=1;", 70.0, 80.0),
            ("shape=umlDestroy;whiteSpace=wrap;html=1;", 30.0, 30.0),
        ])),
        ("shape-lollipop", several(&[
            ("shape=lollipop;direction=south;html=1;", 30.0, 10.0),
            ("shape=lollipop;html=1;size=14;", 20.0, 60.0),
        ])),
        ("shape-associative-entity", several(&[
            ("shape=associativeEntity;whiteSpace=wrap;html=1;align=center;", 140.0, 60.0),
            ("shape=transparent;whiteSpace=wrap;html=1;fillColor=#f8cecc;strokeColor=#b85450;", 20.0, 20.0),
        ])),
        ("shape-tape-data-actor", several(&[
            ("shape=tapeData;whiteSpace=wrap;html=1;perimeter=ellipsePerimeter;", 80.0, 80.0),
            ("shape=actor;whiteSpace=wrap;html=1;", 40.0, 60.0),
        ])),
        // Rounded corners of the polygon shapes.
        ("shape-rounded-polygons", several(&[
            ("shape=step;perimeter=stepPerimeter;whiteSpace=wrap;html=1;fixedSize=1;rounded=1;", 120.0, 60.0),
            ("shape=trapezoid;perimeter=trapezoidPerimeter;whiteSpace=wrap;html=1;fixedSize=1;rounded=1;", 120.0, 60.0),
            ("shape=card;whiteSpace=wrap;html=1;rounded=1;", 80.0, 100.0),
            ("shape=offPageConnector;whiteSpace=wrap;html=1;rounded=1;", 80.0, 80.0),
        ])),
        ("shape-rounded-polygons-2", several(&[
            ("shape=manualInput;whiteSpace=wrap;html=1;rounded=1;", 80.0, 80.0),
            ("shape=dataStorage;whiteSpace=wrap;html=1;fixedSize=1;rounded=1;", 100.0, 80.0),
            ("shape=loopLimit;whiteSpace=wrap;html=1;rounded=1;", 100.0, 80.0),
            ("shape=singleArrow;whiteSpace=wrap;html=1;rounded=1;", 100.0, 60.0),
            ("shape=cross;whiteSpace=wrap;html=1;rounded=1;", 80.0, 80.0),
        ])),
        // Direction, with and without flips and rotation.
        ("transform-direction", several(&[
            ("triangle;direction=south;whiteSpace=wrap;html=1;", 80.0, 60.0),
            ("triangle;direction=north;whiteSpace=wrap;html=1;", 80.0, 60.0),
            ("triangle;direction=west;whiteSpace=wrap;html=1;", 60.0, 80.0),
            ("shape=step;perimeter=stepPerimeter;whiteSpace=wrap;html=1;fixedSize=1;direction=north;", 60.0, 100.0),
        ])),
        ("transform-direction-flip", several(&[
            ("shape=card;whiteSpace=wrap;html=1;direction=south;", 100.0, 60.0),
            ("shape=card;whiteSpace=wrap;html=1;direction=south;flipH=1;", 100.0, 60.0),
            ("shape=card;whiteSpace=wrap;html=1;direction=north;flipV=1;", 100.0, 60.0),
            ("shape=cylinder3;whiteSpace=wrap;html=1;size=15;direction=south;", 60.0, 80.0),
            ("shape=cube;whiteSpace=wrap;html=1;direction=west;", 80.0, 60.0),
        ])),
        // Named styles and colours taken from the parent.
        ("paint-named-styles", several(&[
            ("text;html=1;fillColor=#fff2cc;strokeColor=#d6b656;", 60.0, 30.0),
            ("plain-blue;gradientColor=none;whiteSpace=wrap;html=1;", 80.0, 40.0),
            ("ellipse;plain-red;gradientColor=none;whiteSpace=wrap;html=1;", 80.0, 40.0),
            ("rhombus;plain-green;gradientColor=none;whiteSpace=wrap;html=1;", 80.0, 60.0),
            ("group;", 40.0, 40.0),
        ])),
        ("paint-inherit", {
            let mut f = File::new();
            let p = f.shape("", "whiteSpace=wrap;html=1;fillColor=#dae8fc;strokeColor=#6c8ebf;strokeWidth=2;", 40.0, 40.0, 260.0, 120.0);
            f.shape_in(&p, "", "ellipse;whiteSpace=wrap;html=1;fillColor=inherit;strokeColor=inherit;", 20.0, 20.0, 80.0, 60.0);
            let q = f.shape_in(&p, "", "whiteSpace=wrap;html=1;fillColor=#f8cecc;strokeColor=inherit;", 130.0, 20.0, 110.0, 80.0);
            f.shape_in(&q, "", "rhombus;whiteSpace=wrap;html=1;fillColor=inherit;strokeColor=inherit;", 20.0, 15.0, 60.0, 50.0);
            f.finish()
        }),
        // Containers.
        ("container-swimlane", {
            let mut f = File::new();
            let lane = f.shape("", "swimlane;whiteSpace=wrap;html=1;", 40.0, 40.0, 200.0, 160.0);
            f.shape_in(&lane, "", b, 40.0, 60.0, 120.0, 60.0);
            f.finish()
        }),
        ("container-swimlane-start-size", several(&[
            ("swimlane;whiteSpace=wrap;html=1;startSize=40;", 160.0, 120.0),
            ("swimlane;whiteSpace=wrap;html=1;startSize=0;", 120.0, 120.0),
            ("swimlane;whiteSpace=wrap;html=1;startSize=30;fillColor=#dae8fc;strokeColor=#6c8ebf;", 160.0, 120.0),
        ])),
        ("container-swimlane-vertical", {
            let mut f = File::new();
            let lane = f.shape("", "swimlane;horizontal=0;whiteSpace=wrap;html=1;", 40.0, 40.0, 240.0, 120.0);
            f.shape_in(&lane, "", b, 60.0, 30.0, 120.0, 60.0);
            f.shape("", "swimlane;horizontal=0;whiteSpace=wrap;html=1;startSize=40;fillColor=#d5e8d4;strokeColor=#82b366;", 320.0, 40.0, 160.0, 120.0);
            f.finish()
        }),
        ("container-swimlane-line-and-fill", several(&[
            ("swimlane;whiteSpace=wrap;html=1;swimlaneLine=0;", 140.0, 100.0),
            ("swimlane;whiteSpace=wrap;html=1;swimlaneFillColor=#fff2cc;", 140.0, 100.0),
            ("swimlane;whiteSpace=wrap;html=1;fillColor=#f8cecc;strokeColor=#b85450;swimlaneFillColor=#ffffff;swimlaneLine=0;", 140.0, 100.0),
        ])),
        ("container-swimlane-rounded", several(&[
            ("swimlane;whiteSpace=wrap;html=1;rounded=1;", 160.0, 120.0),
            ("swimlane;whiteSpace=wrap;html=1;rounded=1;arcSize=30;swimlaneFillColor=#dae8fc;", 160.0, 120.0),
            ("swimlane;horizontal=0;whiteSpace=wrap;html=1;rounded=1;", 160.0, 100.0),
        ])),
        ("container-swimlane-no-head-or-body", several(&[
            ("swimlane;whiteSpace=wrap;html=1;swimlaneHead=0;", 140.0, 100.0),
            ("swimlane;whiteSpace=wrap;html=1;swimlaneBody=0;", 140.0, 100.0),
            ("swimlane;whiteSpace=wrap;html=1;separatorColor=#b85450;", 140.0, 100.0),
        ])),
        ("container-swimlane-collapsed", {
            let mut f = File::new();
            let lane = cell_with(&mut f, "1", "", "swimlane;whiteSpace=wrap;html=1;", "collapsed=\"1\"", (40.0, 40.0, 160.0, 23.0), Some((40.0, 40.0, 160.0, 140.0)));
            f.shape_in(&lane, "", b, 20.0, 50.0, 120.0, 60.0);
            let open = f.shape("", "swimlane;whiteSpace=wrap;html=1;", 240.0, 40.0, 160.0, 140.0);
            f.shape_in(&open, "", b, 20.0, 50.0, 120.0, 60.0);
            f.finish()
        }),
        ("container-swimlane-nested", {
            let mut f = File::new();
            let pool = f.shape("", "swimlane;horizontal=0;whiteSpace=wrap;html=1;startSize=20;", 40.0, 40.0, 380.0, 240.0);
            let a = f.shape_in(&pool, "", "swimlane;horizontal=0;whiteSpace=wrap;html=1;startSize=20;", 20.0, 0.0, 360.0, 120.0);
            let c = f.shape_in(&pool, "", "swimlane;horizontal=0;whiteSpace=wrap;html=1;startSize=20;", 20.0, 120.0, 360.0, 120.0);
            let x = f.shape_in(&a, "", b, 60.0, 30.0, 100.0, 60.0);
            let y = f.shape_in(&c, "", b, 200.0, 30.0, 100.0, 60.0);
            f.edge("", "html=1;endArrow=none;", &x, &y, &[]);
            f.finish()
        }),
        ("container-group", {
            let mut f = File::new();
            let g = f.shape("", "group;", 40.0, 40.0, 240.0, 100.0);
            f.shape_in(&g, "", b, 0.0, 0.0, 100.0, 60.0);
            f.shape_in(&g, "", "ellipse;whiteSpace=wrap;html=1;", 140.0, 40.0, 100.0, 60.0);
            f.finish()
        }),
        ("container-collapsed-box", {
            let mut f = File::new();
            let g = cell_with(&mut f, "1", "", "whiteSpace=wrap;html=1;container=1;fillColor=#dae8fc;strokeColor=#6c8ebf;", "collapsed=\"1\"", (40.0, 40.0, 120.0, 40.0), Some((40.0, 40.0, 240.0, 160.0)));
            f.shape_in(&g, "", b, 20.0, 60.0, 100.0, 60.0);
            f.finish()
        }),
        ("container-partial-rectangle", several(&[
            ("shape=partialRectangle;whiteSpace=wrap;html=1;top=0;bottom=0;fillColor=none;", 100.0, 60.0),
            ("shape=partialRectangle;whiteSpace=wrap;html=1;left=0;right=0;fillColor=#dae8fc;strokeColor=#6c8ebf;", 100.0, 60.0),
            ("shape=partialRectangle;whiteSpace=wrap;html=1;right=0;top=0;", 100.0, 60.0),
            ("shape=partialRectangle;whiteSpace=wrap;html=1;bottom=0;strokeWidth=3;", 100.0, 60.0),
        ])),
        ("container-partial-rectangle-sides", several(&[
            ("shape=partialRectangle;whiteSpace=wrap;html=1;top=0;left=0;right=0;fillColor=none;", 100.0, 40.0),
            ("shape=partialRectangle;whiteSpace=wrap;html=1;left=0;fillColor=#fff2cc;", 100.0, 40.0),
            ("shape=partialRectangle;whiteSpace=wrap;html=1;top=0;left=0;bottom=0;right=0;fillColor=#d5e8d4;", 100.0, 40.0),
            ("shape=partialRectangle;whiteSpace=wrap;html=1;bottom=0;right=0;strokeColor=#b85450;", 100.0, 40.0),
        ])),
        ("container-table", table(
            "shape=table;startSize=0;container=1;collapsible=0;childLayout=tableLayout;",
            0.0, 3, 3, &|_, _| CELL.to_owned(),
        )),
        ("container-table-title", table(
            "shape=table;startSize=30;container=1;collapsible=0;childLayout=tableLayout;fillColor=#dae8fc;strokeColor=#6c8ebf;",
            30.0, 2, 3, &|_, _| CELL.to_owned(),
        )),
        ("container-table-colors", table(
            "shape=table;startSize=0;container=1;collapsible=0;childLayout=tableLayout;strokeColor=#b85450;strokeWidth=2;",
            0.0, 3, 2, &|r, c| if (r + c) % 2 == 0 { CELL.to_owned() } else { CELL.replace("fillColor=none", "fillColor=#f8cecc") },
        )),
        ("container-table-no-lines", {
            let mut f = String::new();
            f.push_str(&table(
                "shape=table;startSize=0;container=1;collapsible=0;childLayout=tableLayout;rowLines=0;",
                0.0, 3, 3, &|_, _| CELL.to_owned(),
            ));
            f
        }),
        ("container-table-column-lines-off", table(
            "shape=table;startSize=0;container=1;collapsible=0;childLayout=tableLayout;columnLines=0;rounded=1;",
            0.0, 3, 3, &|_, _| CELL.to_owned(),
        )),
        ("container-table-spans", {
            // The first cell spans two columns and the last cell of the first
            // column two rows; a spanning cell keeps its own size in
            // alternateBounds and the cells it covers are hidden.
            let mut f = File::new();
            let (cw, ch) = (60.0, 30.0);
            let t = f.shape("", "shape=table;startSize=0;container=1;collapsible=0;childLayout=tableLayout;", 40.0, 40.0, cw * 3.0, ch * 3.0);
            for r in 0..3 {
                let row = f.shape_in(&t, "", ROW, 0.0, ch * r as f64, cw * 3.0, ch);
                for c in 0..3 {
                    let at = (cw * c as f64, 0.0);
                    match (r, c) {
                        (0, 0) => {
                            cell_with(&mut f, &row, "", &format!("{CELL}colspan=2;"), "", (at.0, at.1, cw * 2.0, ch), Some((0.0, 0.0, cw, ch)));
                        }
                        (0, 1) => {
                            cell_with(&mut f, &row, "", CELL, "visible=\"0\"", (at.0, at.1, cw, ch), None);
                        }
                        (1, 2) => {
                            cell_with(&mut f, &row, "", &format!("{CELL}rowspan=2;"), "", (at.0, at.1, cw, ch * 2.0), Some((0.0, 0.0, cw, ch)));
                        }
                        (2, 2) => {
                            cell_with(&mut f, &row, "", CELL, "visible=\"0\"", (at.0, at.1, cw, ch), None);
                        }
                        _ => {
                            f.shape_in(&row, "", CELL, at.0, at.1, cw, ch);
                        }
                    }
                }
            }
            f.finish()
        }),
        // Images.
        ("image-png", one(&format!("shape=image;verticalLabelPosition=bottom;labelBackgroundColor=default;verticalAlign=top;aspect=fixed;imageAspect=0;image={PNG};"), 96.0, 72.0)),
        ("image-jpeg", one(&format!("shape=image;html=1;imageAspect=0;image={JPEG};"), 96.0, 72.0)),
        ("image-svg", one(&format!("shape=image;html=1;image={SVG};"), 120.0, 60.0)),
        ("image-alpha-over-fill", {
            let mut f = File::new();
            f.shape("", "whiteSpace=wrap;html=1;fillColor=#d5e8d4;strokeColor=#82b366;", 40.0, 40.0, 160.0, 80.0);
            f.shape("", &format!("shape=image;html=1;image={PNG_ALPHA};"), 60.0, 50.0, 64.0, 64.0);
            f.shape("", &format!("shape=image;html=1;opacity=50;image={PNG_ALPHA};"), 130.0, 50.0, 64.0, 64.0);
            f.finish()
        }),
        ("image-aspect", {
            let img = |extra: &str| format!("shape=image;html=1;{extra}image={PNG};");
            several(&[
                (&img(""), 120.0, 40.0),
                (&img("imageAspect=0;"), 120.0, 40.0),
                (&img(""), 40.0, 90.0),
                (&img("imageAspect=0;"), 40.0, 90.0),
            ])
        }),
        ("image-named-style", {
            let mut f = File::new();
            f.shape("", &format!("image;html=1;image={PNG};"), 40.0, 40.0, 64.0, 48.0);
            f.shape("", &format!("image;html=1;image={SVG};"), 160.0, 40.0, 80.0, 40.0);
            f.shape("", &format!("image;html=1;flipH=1;image={SVG};"), 290.0, 40.0, 80.0, 40.0);
            f.finish()
        }),
        ("image-background-border", {
            let img = |extra: &str| format!("shape=image;html=1;{extra}image={PNG_ALPHA};");
            several(&[
                (&img("imageBackground=#fff2cc;"), 60.0, 60.0),
                (&img("imageBorder=#b85450;"), 60.0, 60.0),
                (&img("imageBackground=#dae8fc;imageBorder=#6c8ebf;strokeWidth=2;"), 90.0, 60.0),
            ])
        }),
        ("image-in-rectangle", {
            let cell = |extra: &str| format!("whiteSpace=wrap;html=1;{extra}image={PNG};");
            several(&[
                (&cell(""), 120.0, 60.0),
                (&cell("imageWidth=32;imageHeight=24;"), 120.0, 60.0),
                (&cell("rounded=1;fillColor=#dae8fc;strokeColor=#6c8ebf;imageWidth=32;imageHeight=24;imageAlign=center;"), 120.0, 60.0),
            ])
        }),
        ("image-label-shape", {
            let cell = |extra: &str| format!("label;whiteSpace=wrap;html=1;{extra}image={PNG};");
            several(&[
                (&cell(""), 140.0, 60.0),
                (&cell("imageAlign=right;imageVerticalAlign=top;"), 140.0, 60.0),
                (&cell("imageAlign=center;imageVerticalAlign=bottom;imageWidth=40;imageHeight=30;"), 140.0, 80.0),
            ])
        }),
        ("image-icon-style", one(&format!("icon;html=1;image={PNG};"), 60.0, 60.0)),
        // Perimeters: lines from all around end on the outline.
        ("perimeter-triangle", perimeter("triangle;whiteSpace=wrap;html=1;", 100.0, 120.0)),
        ("perimeter-triangle-south", perimeter("triangle;direction=south;whiteSpace=wrap;html=1;", 120.0, 100.0)),
        ("perimeter-triangle-north", perimeter("triangle;direction=north;whiteSpace=wrap;html=1;", 120.0, 100.0)),
        ("perimeter-triangle-west", perimeter("triangle;direction=west;whiteSpace=wrap;html=1;", 100.0, 120.0)),
        ("perimeter-parallelogram", perimeter("shape=parallelogram;perimeter=parallelogramPerimeter;whiteSpace=wrap;html=1;fixedSize=1;", 160.0, 80.0)),
        ("perimeter-parallelogram-relative", perimeter("shape=parallelogram;perimeter=parallelogramPerimeter;whiteSpace=wrap;html=1;size=0.3;", 160.0, 80.0)),
        ("perimeter-hexagon", perimeter("shape=hexagon;perimeter=hexagonPerimeter2;whiteSpace=wrap;html=1;fixedSize=1;", 160.0, 100.0)),
        ("perimeter-hexagon-relative", perimeter("shape=hexagon;perimeter=hexagonPerimeter2;whiteSpace=wrap;html=1;size=0.2;", 160.0, 100.0)),
        ("perimeter-orthogonal", perimeter("whiteSpace=wrap;html=1;perimeter=orthogonalPerimeter;", 140.0, 80.0)),
        ("perimeter-step", perimeter("shape=step;perimeter=stepPerimeter;whiteSpace=wrap;html=1;fixedSize=1;", 160.0, 80.0)),
        ("perimeter-step-relative", perimeter("shape=step;perimeter=stepPerimeter;whiteSpace=wrap;html=1;size=0.3;", 160.0, 80.0)),
        ("perimeter-trapezoid", perimeter("shape=trapezoid;perimeter=trapezoidPerimeter;whiteSpace=wrap;html=1;fixedSize=1;", 160.0, 80.0)),
        ("perimeter-trapezoid-relative", perimeter("shape=trapezoid;perimeter=trapezoidPerimeter;whiteSpace=wrap;html=1;size=0.25;", 160.0, 80.0)),
        ("perimeter-callout", perimeter("shape=callout;whiteSpace=wrap;html=1;perimeter=calloutPerimeter;", 140.0, 100.0)),
        ("perimeter-lifeline", perimeter("shape=umlLifeline;perimeter=lifelinePerimeter;whiteSpace=wrap;html=1;container=1;", 100.0, 200.0)),
        ("perimeter-backbone", perimeter("whiteSpace=wrap;html=1;perimeter=backbonePerimeter;backboneSize=20;", 160.0, 80.0)),
        ("perimeter-center", perimeter("ellipse;whiteSpace=wrap;html=1;perimeter=centerPerimeter;fillColor=none;", 80.0, 80.0)),
        ("perimeter-none-set-on-shape", perimeter("shape=cloud;whiteSpace=wrap;html=1;", 140.0, 90.0)),
        ("perimeter-flipped-step", perimeter("shape=step;perimeter=stepPerimeter;whiteSpace=wrap;html=1;fixedSize=1;flipH=1;", 160.0, 80.0)),
    ];
    // Label bounds of the shapes that keep part of themselves free of text.
    let mut f = File::new();
    for (i, style) in [
        "shape=cube;whiteSpace=wrap;html=1;boundedLbl=1;backgroundOutline=1;darkOpacity=0.05;darkOpacity2=0.1;",
        "shape=callout;whiteSpace=wrap;html=1;perimeter=calloutPerimeter;",
        "shape=document;whiteSpace=wrap;html=1;boundedLbl=1;",
        "shape=process;whiteSpace=wrap;html=1;backgroundOutline=1;",
    ]
    .iter()
    .enumerate()
    {
        f.shape("Label", style, 40.0 + 160.0 * i as f64, 40.0, 120.0, 80.0);
    }
    out.push(("label-shape-bounds", f.finish()));
    let mut f = File::new();
    let lane = f.shape(
        "Lane",
        "swimlane;whiteSpace=wrap;html=1;",
        40.0,
        40.0,
        160.0,
        100.0,
    );
    f.shape_in(&lane, "Step", b, 20.0, 40.0, 120.0, 40.0);
    f.shape(
        "Side",
        "swimlane;horizontal=0;whiteSpace=wrap;html=1;",
        240.0,
        40.0,
        160.0,
        100.0,
    );
    out.push(("label-swimlane-title", f.finish()));
    let _ = s;
    out
}
