// Ported from jgraph/drawio src/main/webapp/js/grapheditor/Graph.js
// (visitTableCells, getTableLines, paintTableCellLines), Shapes.js
// (TableShape.paintTableForeground, TableLineShape.paintTableLine) and
// mxgraph/src/view/mxGraph.js (getActualStartSize, getSwimlaneDirection) at
// 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! The grid of a table: the row and column lines the table draws under its
//! cells, and the parts of them a filled row or cell draws again over its fill.

use diagrove_geom::{Affine, Path, Point, Rect};
use diagrove_model::{Element, ElementKind};
use diagrove_shapes::ShapeKind;
use diagrove_style::Style;

use crate::sketch::{Figure, Sketch};
use crate::{Builder, Item, Stroke};

/// One table cell as `visitTableCells` hands it to its visitor.
struct Visit {
    row: usize,
    col: usize,
    rowspan: i64,
    colspan: i64,
    /// The bottom right corner of the cell, relative to the table.
    point: Point,
}

fn int(style: &Style, key: &str, default: i64) -> i64 {
    style
        .get(key)
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .map_or(default, |v| v.trunc() as i64)
}

/// mxGraph.getActualStartSize: the title size of a swimlane-like cell as the room
/// it takes on the left and at the top.
fn actual_start(style: &Style) -> Point {
    if !ShapeKind::from_style(style).is_swimlane() {
        return Point::ZERO;
    }
    let size = int(style, "startSize", 40) as f64;
    let horizontal = diagrove_shapes::swimlane_horizontal(style);
    let mut n: i64 = if horizontal { 0 } else { 3 };
    match style.get("direction") {
        Some("north") => n -= 1,
        Some("west") => n += 2,
        Some("south") => n += 1,
        _ => {}
    }
    let odd = n.rem_euclid(2) == 1;
    if style.flag("flipH", false) && odd {
        n += 2;
    }
    if style.flag("flipV", false) && !odd {
        n += 2;
    }
    match n.rem_euclid(4) {
        0 => Point::new(0.0, size),
        3 => Point::new(size, 0.0),
        _ => Point::ZERO,
    }
}

fn is_table(element: &Element) -> bool {
    element.kind == ElementKind::Shape
        && diagrove_shapes::resolve_named(&element.style).get("childLayout") == Some("tableLayout")
}

fn shapes<'a>(builder: &Builder<'a>, id: &str) -> Vec<&'a Element> {
    builder
        .children
        .get(id)
        .map(|kids| {
            kids.iter()
                .copied()
                .filter(|e| e.kind == ElementKind::Shape)
                .collect()
        })
        .unwrap_or_default()
}

fn visit_cells(
    builder: &Builder,
    table: &Element,
    mut visitor: impl FnMut(&Visit, usize, usize, f64, f64),
) {
    let rows = shapes(builder, &table.id);
    let start = actual_start(&diagrove_shapes::resolve_named(&table.style));
    let mut last_row: Option<Vec<Option<Visit>>> = None;
    for (i, row) in rows.iter().enumerate() {
        let row_style = diagrove_shapes::resolve_named(&row.style);
        let row_start = actual_start(&row_style);
        let cols = shapes(builder, &row.id);
        let mut current: Vec<Option<Visit>> = Vec::with_capacity(cols.len());
        let mut last_col: Option<usize> = None;
        for (j, cell) in cols.iter().enumerate() {
            let Some(geometry) = cell.geometry.as_ref() else {
                current.push(None);
                continue;
            };
            let size = geometry.alternate_bounds.unwrap_or_else(|| geometry.rect());
            let before = last_col.and_then(|k| current[k].as_ref());
            let above = last_row.as_ref();
            let x = before.map_or(start.x + row_start.x, |c| c.point.x);
            let y = above
                .and_then(|r| r.first())
                .and_then(Option::as_ref)
                .map_or(start.y + row_start.y, |c| c.point.y);
            let mut visit = Visit {
                row: i,
                col: j,
                rowspan: 1,
                colspan: 1,
                point: Point::new(size.width + x, size.height + y),
            };
            let spanned = above
                .and_then(|r| r.get(j))
                .and_then(Option::as_ref)
                .filter(|c| c.rowspan > 1);
            if let Some(over) = spanned {
                visit.rowspan = over.rowspan - 1;
                visit.colspan = over.colspan;
            } else if let Some(left) = before.filter(|c| c.colspan > 1) {
                visit.rowspan = left.rowspan;
                visit.colspan = left.colspan - 1;
            } else {
                let style = diagrove_shapes::resolve_named(&cell.style);
                visit.rowspan = int(&style, "rowspan", 1);
                visit.colspan = int(&style, "colspan", 1);
            }
            let head = row_style
                .get("swimlaneHead")
                .is_none_or(|v| v.trim() == "1")
                && row_style.get("strokeColor").is_some_and(|v| v != "none");
            visitor(
                &visit,
                cols.len(),
                rows.len(),
                start.x + if head { row_start.x } else { 0.0 },
                start.y + if head { row_start.y } else { 0.0 },
            );
            current.push(Some(visit));
            last_col = Some(j);
        }
        last_row = Some(current);
    }
}

/// A line of the grid; `None` lifts the pen.
type Line = Vec<Option<Point>>;

fn lines(builder: &Builder, table: &Element, horizontal: bool, vertical: bool) -> Vec<Line> {
    let mut hl: Vec<Option<Line>> = Vec::new();
    let mut vl: Vec<Option<Line>> = Vec::new();
    if !horizontal && !vertical {
        return Vec::new();
    }
    fn slot(lines: &mut Vec<Option<Line>>, index: usize, first: Point) -> &mut Line {
        if lines.len() <= index {
            lines.resize(index + 1, None);
        }
        lines[index].get_or_insert_with(|| vec![Some(first)])
    }
    visit_cells(builder, table, |cell, cols, rows, x0, y0| {
        if horizontal && cell.row + 1 < rows {
            let line = slot(&mut hl, cell.row, Point::new(x0, cell.point.y));
            if cell.rowspan > 1 {
                line.push(None);
            }
            line.push(Some(cell.point));
        }
        if vertical && cell.col + 1 < cols {
            let line = slot(&mut vl, cell.col, Point::new(cell.point.x, y0));
            if cell.colspan > 1 {
                line.push(None);
            }
            line.push(Some(cell.point));
        }
    });
    hl.into_iter().chain(vl).flatten().collect()
}

/// Adds the grid lines of the table `element` with the bounds `rect`. The lines
/// follow the cells, which a rotation of the table does not turn.
pub(crate) fn push_lines(
    builder: &mut Builder,
    element: &Element,
    rect: Rect,
    stroke: Option<&Stroke>,
    offset: f64,
    mut sketch: Option<&mut Sketch>,
) {
    let style = &element.style;
    let Some(stroke) = stroke else {
        return;
    };
    let start = diagrove_shapes::title_size(style);
    let room = if diagrove_shapes::swimlane_horizontal(style) {
        rect.height
    } else {
        rect.width
    };
    if element.collapsed || start >= room {
        return;
    }
    let on = |key: &str| style.get(key).is_none_or(|v| v.trim() != "0");
    // A sketched table draws its lines rough, from the unshifted points.
    let shift = if sketch.is_some() { 0.0 } else { offset };
    let (dx, dy) = (rect.x + shift, rect.y + shift);
    for line in lines(builder, element, on("rowLines"), on("columnLines")) {
        let mut path = Path::new();
        let mut last: Option<Point> = None;
        let mut drawn = false;
        for point in line {
            if let Some(p) = point {
                if last.is_none() {
                    path.move_to(p.x + dx, p.y + dy);
                } else {
                    path.line_to(p.x + dx, p.y + dy);
                    drawn = true;
                }
            }
            last = point;
        }
        if !drawn {
            continue;
        }
        match sketch.as_deref_mut() {
            Some(sketch) => sketch.draw(
                &mut builder.scene.items,
                &element.id,
                &Figure::Path(&path),
                None,
                Some(stroke),
                &Affine::IDENTITY,
                offset,
                None,
            ),
            None => builder.scene.items.push(Item {
                path,
                fill: None,
                stroke: Some(stroke.clone()),
                element: element.id.clone(),
                ..Item::default()
            }),
        }
    }
}

/// Draws again the grid lines along the sides of a filled table row or cell with
/// a swimlane-like shape, which its fill has half covered. `rect` is the cell's
/// paint bounds and `transform` the one its shape is drawn with.
pub(crate) fn push_cell_lines(
    builder: &mut Builder,
    element: &Element,
    rect: Rect,
    stroke: Option<&Stroke>,
    transform: &Affine,
    offset: f64,
    mut sketch: Option<&mut Sketch>,
) {
    let style = &element.style;
    let Some(stroke) = stroke else {
        return;
    };
    if style.get("direction").is_some_and(|d| d != "east") {
        return;
    }
    let page = builder.page;
    let Some(parent) = element.parent.as_deref().and_then(|id| page.get(id)) else {
        return;
    };
    let on = |table: &Element, key: &str| {
        diagrove_shapes::resolve_named(&table.style)
            .get(key)
            .is_none_or(|v| v.trim() != "0")
    };
    let index = |siblings: &[&Element]| siblings.iter().position(|e| e.id == element.id);
    let (top, bottom);
    let (mut left, mut right) = (false, false);
    let mut area = rect;
    if is_table(parent) {
        let rows = shapes(builder, &parent.id);
        let Some(i) = index(&rows) else {
            return;
        };
        let row_lines = on(parent, "rowLines");
        top = row_lines && i > 0;
        bottom = row_lines && i + 1 < rows.len();
        let start = diagrove_shapes::title_size(style);
        if diagrove_shapes::swimlane_horizontal(style) {
            area.height = start.min(rect.height);
        } else {
            area.width = start.min(rect.width);
        }
    } else {
        let Some(table) = parent
            .parent
            .as_deref()
            .and_then(|id| page.get(id))
            .filter(|t| parent.kind == ElementKind::Shape && is_table(t))
        else {
            return;
        };
        let rows = shapes(builder, &table.id);
        let cols = shapes(builder, &parent.id);
        let (Some(r), Some(c)) = (rows.iter().position(|e| e.id == parent.id), index(&cols)) else {
            return;
        };
        let (row_lines, column_lines) = (on(table, "rowLines"), on(table, "columnLines"));
        top = row_lines && r > 0;
        bottom = row_lines && r + 1 < rows.len();
        left = column_lines && c > 0;
        right = column_lines && c + 1 < cols.len();
    }
    let (x0, y0, x1, y1) = (area.x, area.y, area.right(), area.bottom());
    let sides = [
        (top, (x0, y0, x1, y0)),
        (bottom, (x0, y1, x1, y1)),
        (left, (x0, y0, x0, y1)),
        (right, (x1, y0, x1, y1)),
    ];
    for (_, (ax, ay, bx, by)) in sides.into_iter().filter(|(wanted, _)| *wanted) {
        let mut path = Path::new();
        path.move_to(ax, ay);
        path.line_to(bx, by);
        let stroke = Stroke {
            dash: Vec::new(),
            ..stroke.clone()
        };
        match sketch.as_deref_mut() {
            Some(sketch) => sketch.draw(
                &mut builder.scene.items,
                &element.id,
                &Figure::Path(&path),
                None,
                Some(&stroke),
                transform,
                offset,
                None,
            ),
            None => builder.scene.items.push(Item {
                path: path.transformed(&transform.then(&Affine::translate(offset, offset))),
                fill: None,
                stroke: Some(stroke),
                element: element.id.clone(),
                ..Item::default()
            }),
        }
    }
}
