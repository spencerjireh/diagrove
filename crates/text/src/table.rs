//! Table layout for label markup: the automatic table layout algorithm with
//! separated or collapsed borders, as measured in Chromium.
//!
//! What was measured (docs/specs/05-rendering-and-text.md has the numbers):
//! column widths come from the cells' minimum and maximum content widths; a table
//! narrower than its maximum shares the space between minimum and maximum in
//! proportion to the difference; a table wider than its maximum gives the excess to
//! the automatic columns in proportion to their maximum widths. Widths and heights
//! land on the 1/64 px layout grid, the last column or row takes the remainder.

use std::rc::Rc;

use diagrove_geom::Rect;

use crate::css::Rgba;
use crate::html::{Element, Node};
use crate::layout::{block_x, Avail, BoxFrag, Content, Engine, LBox, Laid, ListCounter, Margins};
use crate::style::{
    self, lu_floor, Border, BorderStyle, Context, Display, Size, Style, VAlign, BOTTOM, LEFT,
    RIGHT, TOP,
};

/// Rows and columns beyond these are dropped; no real label comes near.
const MAX_ROWS: usize = 2000;
const MAX_COLS: usize = 500;

pub(crate) struct Cell {
    lbox: LBox,
    row: usize,
    col: usize,
    rowspan: usize,
    colspan: usize,
    /// Specified content-box width and height of the cell.
    width: Size,
    height: Size,
    valign: VAlign,
    /// Backgrounds of the row group and the row, painted under the cell.
    under: Vec<Rc<Style>>,
}

struct Row {
    height: Size,
}

/// One collapsed border edge segment along a grid line.
#[derive(Clone, Copy)]
struct Edge {
    width: f64,
    style: BorderStyle,
    color: Rgba,
}

const NO_EDGE: Edge = Edge {
    width: 0.0,
    style: BorderStyle::None,
    color: Rgba::TRANSPARENT,
};

struct Collapsed {
    /// `vertical[row][boundary]`, boundary in `0..=cols`.
    vertical: Vec<Vec<Edge>>,
    /// `horizontal[boundary][col]`, boundary in `0..=rows`.
    horizontal: Vec<Vec<Edge>>,
    /// Half widths of the table's outer edges: top, right, bottom, left.
    outer: [f64; 4],
}

pub(crate) struct TableBox {
    captions: Vec<LBox>,
    cells: Vec<Cell>,
    rows: Vec<Row>,
    cols: usize,
    collapsed: Option<Collapsed>,
    /// The table is a child of the label's root box, whose height can be definite.
    in_root: bool,
}

/// A row element and the style of the row group it is in.
type RowSource<'a> = (&'a Element, Option<Rc<Style>>);

pub(crate) fn build(
    engine: &mut Engine<'_>,
    el: &Element,
    style: &Rc<Style>,
    cx: Context,
    depth: usize,
) -> TableBox {
    let cell_cx = Context {
        cell_padding: el
            .attr("cellpadding")
            .and_then(|v| v.trim().trim_end_matches("px").parse::<f64>().ok())
            .map(|v| v.max(0.0)),
        cell_border: el
            .attr("border")
            .is_some_and(|v| v.trim().parse::<f64>().map_or(true, |w| w >= 1.0)),
        ..cx
    };
    let mut table = TableBox {
        captions: Vec::new(),
        cells: Vec::new(),
        rows: Vec::new(),
        cols: 0,
        collapsed: None,
        in_root: depth <= 1,
    };
    // Rows in display order: header groups, bodies and stray rows, footer groups.
    let mut sections: [Vec<RowSource<'_>>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for node in &el.children {
        let Node::Element(child) = node else { continue };
        let computed = style::compute(child, style, cell_cx, engine.fonts, &mut engine.notes);
        match computed.display {
            Display::Caption => {
                let mut computed = computed;
                computed.display = Display::Block;
                table.captions.push(engine.build_box(
                    child,
                    computed,
                    cx,
                    &mut ListCounter::default(),
                    depth + 1,
                ));
            }
            Display::RowGroup => {
                let slot = match child.tag.as_str() {
                    "thead" => 0,
                    "tfoot" => 2,
                    _ => 1,
                };
                let group = Rc::new(computed);
                for node in &child.children {
                    if let Node::Element(row) = node {
                        if row.tag == "tr" {
                            sections[slot].push((row, Some(Rc::clone(&group))));
                        }
                    }
                }
            }
            Display::Row => sections[1].push((child, None)),
            _ => {}
        }
    }
    // Which grid slots are taken, for placing cells past row spans.
    let mut taken: Vec<Vec<bool>> = Vec::new();
    for (row_el, group) in sections.into_iter().flatten() {
        if table.rows.len() >= MAX_ROWS {
            engine
                .notes
                .add("table has too many rows; the rest are left out");
            break;
        }
        let parent = group.as_deref().unwrap_or(style);
        let row_style = Rc::new(style::compute(
            row_el,
            parent,
            cell_cx,
            engine.fonts,
            &mut engine.notes,
        ));
        let r = table.rows.len();
        table.rows.push(Row {
            height: row_style.height,
        });
        if taken.len() <= r {
            taken.resize(r + 1, Vec::new());
        }
        let mut c = 0;
        for node in &row_el.children {
            let Node::Element(cell_el) = node else {
                continue;
            };
            if !matches!(cell_el.tag.as_str(), "td" | "th") {
                continue;
            }
            let mut computed = style::compute(
                cell_el,
                &row_style,
                cell_cx,
                engine.fonts,
                &mut engine.notes,
            );
            if computed.display == Display::None {
                continue;
            }
            while taken[r].get(c).copied().unwrap_or(false) {
                c += 1;
            }
            if c >= MAX_COLS {
                engine
                    .notes
                    .add("table has too many columns; the rest are left out");
                break;
            }
            let (width, height, valign) =
                (computed.width, computed.height, computed.vertical_align);
            computed.width = Size::Auto;
            computed.height = Size::Auto;
            computed.display = Display::Cell;
            computed.margin = [Size::Px(0.0); 4];
            // Inside the cell, `vertical-align` is about the cell, not its text.
            computed.vertical_align = VAlign::Baseline;
            let lbox = engine.build_box(
                cell_el,
                computed,
                cx,
                &mut ListCounter::default(),
                depth + 1,
            );
            let colspan = lbox.span.0.min(MAX_COLS - c);
            let rowspan = lbox.span.1.min(MAX_ROWS - r);
            for rr in r..r + rowspan {
                if taken.len() <= rr {
                    taken.resize(rr + 1, Vec::new());
                }
                if taken[rr].len() < c + colspan {
                    taken[rr].resize(c + colspan, false);
                }
                for slot in &mut taken[rr][c..c + colspan] {
                    *slot = true;
                }
            }
            let mut under = Vec::new();
            for s in [group.as_ref(), Some(&row_style)].into_iter().flatten() {
                if s.background.is_some() {
                    under.push(Rc::clone(s));
                }
            }
            table.cols = table.cols.max(c + colspan);
            table.cells.push(Cell {
                lbox,
                row: r,
                col: c,
                rowspan,
                colspan,
                width,
                height,
                valign,
                under,
            });
            c += colspan;
        }
    }
    // Row spans do not reach past the last row.
    let rows = table.rows.len();
    for cell in &mut table.cells {
        cell.rowspan = cell.rowspan.min(rows - cell.row);
    }
    if style.border_collapse && rows > 0 && table.cols > 0 {
        table.collapse(style);
    }
    table
}

fn style_rank(style: BorderStyle) -> u8 {
    match style {
        BorderStyle::Double => 8,
        BorderStyle::Solid => 7,
        BorderStyle::Dashed => 6,
        BorderStyle::Dotted => 5,
        BorderStyle::Ridge => 4,
        BorderStyle::Outset => 3,
        BorderStyle::Groove => 2,
        BorderStyle::Inset => 1,
        BorderStyle::None => 0,
    }
}

impl TableBox {
    /// Resolves the collapsed border of every grid edge: the wider border wins,
    /// then the more prominent style, then the cell before the table.
    fn collapse(&mut self, table: &Style) {
        let (rows, cols) = (self.rows.len(), self.cols);
        let mut vertical = vec![vec![NO_EDGE; cols + 1]; rows];
        let mut horizontal = vec![vec![NO_EDGE; cols]; rows + 1];
        let offer = |slot: &mut Edge, style: &Style, side: usize| {
            let b = style.border[side];
            let width = b.used();
            if width <= 0.0 {
                return;
            }
            let better = width > slot.width
                || (width == slot.width && style_rank(b.style) > style_rank(slot.style));
            if better {
                *slot = Edge {
                    width,
                    style: b.style,
                    color: style.border_color(side),
                };
            }
        };
        for cell in &self.cells {
            let s = &cell.lbox.style;
            let (r0, r1) = (cell.row, cell.row + cell.rowspan);
            let (c0, c1) = (cell.col, cell.col + cell.colspan);
            for row in vertical.iter_mut().take(r1).skip(r0) {
                offer(&mut row[c0], s, LEFT);
                offer(&mut row[c1], s, RIGHT);
            }
            for c in c0..c1 {
                offer(&mut horizontal[r0][c], s, TOP);
                offer(&mut horizontal[r1][c], s, BOTTOM);
            }
        }
        for row in &mut vertical {
            offer(&mut row[0], table, LEFT);
            offer(&mut row[cols], table, RIGHT);
        }
        for c in 0..cols {
            offer(&mut horizontal[0][c], table, TOP);
            offer(&mut horizontal[rows][c], table, BOTTOM);
        }
        let half_max = |edges: &mut dyn Iterator<Item = Edge>| {
            edges.map(|e| e.width).fold(0.0, f64::max) / 2.0
        };
        let outer = [
            half_max(&mut horizontal[0].iter().copied()),
            half_max(&mut vertical.iter().map(|r| r[cols])),
            half_max(&mut horizontal[rows].iter().copied()),
            half_max(&mut vertical.iter().map(|r| r[0])),
        ];
        // Each cell is laid out with half of the edges around it as its border.
        for cell in &mut self.cells {
            let (r0, r1) = (cell.row, cell.row + cell.rowspan);
            let (c0, c1) = (cell.col, cell.col + cell.colspan);
            let halves = [
                half_max(&mut horizontal[r0][c0..c1].iter().copied()),
                half_max(&mut vertical[r0..r1].iter().map(|r| r[c1])),
                half_max(&mut horizontal[r1][c0..c1].iter().copied()),
                half_max(&mut vertical[r0..r1].iter().map(|r| r[c0])),
            ];
            let mut s = (*cell.lbox.style).clone();
            for (border, half) in s.border.iter_mut().zip(halves) {
                *border = Border {
                    width: half,
                    style: if half > 0.0 {
                        BorderStyle::Solid
                    } else {
                        BorderStyle::None
                    },
                    color: border.color,
                };
            }
            cell.lbox.style = Rc::new(s);
        }
        self.collapsed = Some(Collapsed {
            vertical,
            horizontal,
            outer,
        });
    }

    /// Space the table itself takes around the columns: left and right.
    fn frame(&self, style: &Style) -> (f64, f64) {
        match &self.collapsed {
            Some(c) => (c.outer[LEFT], c.outer[RIGHT]),
            None => (
                style.border[LEFT].used() + style.padding[LEFT].or_zero(None).max(0.0),
                style.border[RIGHT].used() + style.padding[RIGHT].or_zero(None).max(0.0),
            ),
        }
    }

    fn frame_block(&self, style: &Style) -> (f64, f64) {
        match &self.collapsed {
            Some(c) => (c.outer[TOP], c.outer[BOTTOM]),
            None => (
                style.border[TOP].used() + style.padding[TOP].or_zero(None).max(0.0),
                style.border[BOTTOM].used() + style.padding[BOTTOM].or_zero(None).max(0.0),
            ),
        }
    }

    fn spacing(&self, style: &Style) -> (f64, f64) {
        if self.collapsed.is_some() {
            (0.0, 0.0)
        } else {
            style.border_spacing
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Column {
    min: f64,
    max: f64,
    /// Largest specified pixel width (border box) of a cell in the column.
    fixed: Option<f64>,
    percent: Option<f64>,
}

/// Shares `amount` between `targets` in proportion to `weights` (equally when all
/// weights are zero).
fn share(amount: f64, weights: &[f64]) -> Vec<f64> {
    let total: f64 = weights.iter().sum();
    weights
        .iter()
        .map(|w| {
            if total > 0.0 {
                amount * w / total
            } else {
                amount / weights.len().max(1) as f64
            }
        })
        .collect()
}

fn columns(engine: &mut Engine<'_>, table: &TableBox, style: &Style) -> Vec<Column> {
    let mut cols = vec![Column::default(); table.cols];
    let (hs, _) = table.spacing(style);
    let measure = |engine: &mut Engine<'_>, cell: &Cell| {
        let (min, max) = engine.intrinsic(&cell.lbox);
        let (l, r) = Engine::inline_extras(&cell.lbox.style, None);
        match cell.width {
            // A specified width stands in for the maximum; the minimum stays.
            Size::Px(w) => {
                let outer = if cell.lbox.style.border_box {
                    w.max(l + r)
                } else {
                    w + l + r
                };
                (min, min.max(outer), Some(outer), None)
            }
            Size::Percent(p) => (min, max, None, Some(p)),
            Size::Auto => (min, max, None, None),
        }
    };
    for cell in table.cells.iter().filter(|c| c.colspan == 1) {
        let (min, max, fixed, percent) = measure(engine, cell);
        let col = &mut cols[cell.col];
        col.min = col.min.max(min);
        col.max = col.max.max(max);
        if let Some(f) = fixed {
            col.fixed = Some(col.fixed.map_or(f, |v: f64| v.max(f)));
        }
        if let Some(p) = percent {
            col.percent = Some(col.percent.map_or(p, |v: f64| v.max(p)));
        }
    }
    for col in &mut cols {
        if let Some(f) = col.fixed {
            col.max = col.max.max(f).max(col.min);
        }
    }
    // Cells over several columns widen them where they do not fit.
    let mut spanning: Vec<&Cell> = table.cells.iter().filter(|c| c.colspan > 1).collect();
    spanning.sort_by_key(|c| c.colspan);
    for cell in spanning {
        let (min, max, _, _) = measure(engine, cell);
        let range = cell.col..cell.col + cell.colspan;
        let gaps = hs * (cell.colspan - 1) as f64;
        let weights: Vec<f64> = cols[range.clone()].iter().map(|c| c.max).collect();
        let have_min: f64 = cols[range.clone()].iter().map(|c| c.min).sum();
        if min - gaps > have_min {
            for (col, add) in cols[range.clone()]
                .iter_mut()
                .zip(share(min - gaps - have_min, &weights))
            {
                col.min += add;
                col.max = col.max.max(col.min);
            }
        }
        let have_max: f64 = cols[range.clone()].iter().map(|c| c.max).sum();
        if max - gaps > have_max {
            for (col, add) in cols[range]
                .iter_mut()
                .zip(share(max - gaps - have_max, &weights))
            {
                col.max += add;
            }
        }
    }
    cols
}

/// Column widths for `available` pixels to share between the columns.
fn distribute(cols: &[Column], available: f64) -> Vec<f64> {
    let n = cols.len();
    let min_sum: f64 = cols.iter().map(|c| c.min).sum();
    if n == 0 {
        return Vec::new();
    }
    if available <= min_sum {
        return cols.iter().map(|c| c.min).collect();
    }
    // Successive guesses: minimum widths; percentages applied; specified widths
    // applied; maximum widths everywhere.
    let percent_of = |c: &Column| c.percent.map(|p| (available * p / 100.0).max(c.min));
    let guess_percent: Vec<f64> = cols
        .iter()
        .map(|c| percent_of(c).unwrap_or(c.min))
        .collect();
    let guess_fixed: Vec<f64> = cols
        .iter()
        .zip(&guess_percent)
        .map(|(c, g)| {
            if c.percent.is_none() && c.fixed.is_some() {
                c.max
            } else {
                *g
            }
        })
        .collect();
    let guess_max: Vec<f64> = cols
        .iter()
        .zip(&guess_fixed)
        .map(|(c, g)| {
            if c.percent.is_none() && c.fixed.is_none() {
                c.max
            } else {
                *g
            }
        })
        .collect();
    let guess_min: Vec<f64> = cols.iter().map(|c| c.min).collect();
    let levels = [guess_min, guess_percent, guess_fixed, guess_max];
    let mut widths = levels[0].clone();
    for pair in levels.windows(2) {
        let (lo, hi) = (&pair[0], &pair[1]);
        let (lo_sum, hi_sum): (f64, f64) = (lo.iter().sum(), hi.iter().sum());
        if available >= hi_sum {
            widths.clone_from(hi);
            continue;
        }
        let t = if hi_sum > lo_sum {
            (available - lo_sum) / (hi_sum - lo_sum)
        } else {
            0.0
        };
        widths = lo.iter().zip(hi).map(|(a, b)| a + (b - a) * t).collect();
        return snap_sizes(widths, available);
    }
    // Wider than every column needs: the excess goes to the automatic columns in
    // proportion to their maximum widths, else to the specified ones, else to all.
    let used: f64 = widths.iter().sum();
    let excess = available - used;
    let pick = |f: &dyn Fn(&Column) -> bool| -> Vec<f64> {
        cols.iter()
            .map(|c| if f(c) { c.max } else { 0.0 })
            .collect()
    };
    let mut weights = pick(&|c| c.percent.is_none() && c.fixed.is_none());
    if weights.iter().sum::<f64>() <= 0.0 {
        weights = pick(&|c| c.percent.is_none());
    }
    if weights.iter().sum::<f64>() <= 0.0 {
        weights = widths.clone();
    }
    for (w, add) in widths.iter_mut().zip(share(excess, &weights)) {
        *w += add;
    }
    snap_sizes(widths, available)
}

/// Puts sizes on the layout grid; the last one takes what rounding left over.
fn snap_sizes(mut sizes: Vec<f64>, total: f64) -> Vec<f64> {
    let n = sizes.len();
    let mut used = 0.0;
    for (i, s) in sizes.iter_mut().enumerate() {
        if i + 1 == n {
            *s = (total - used).max(0.0);
        } else {
            *s = lu_floor(*s);
            used += *s;
        }
    }
    sizes
}

pub(crate) fn intrinsic(engine: &mut Engine<'_>, table: &TableBox, style: &Style) -> (f64, f64) {
    let cols = columns(engine, table, style);
    let (hs, _) = table.spacing(style);
    let (l, r) = table.frame(style);
    let gaps = if table.cols > 0 {
        hs * (table.cols + 1) as f64
    } else {
        0.0
    };
    let mut min = cols.iter().map(|c| c.min).sum::<f64>() + gaps + l + r;
    let mut max = cols.iter().map(|c| c.max).sum::<f64>() + gaps + l + r;
    for caption in &table.captions {
        let (cmin, _) = engine.intrinsic(caption);
        min = min.max(cmin);
        max = max.max(cmin);
    }
    if let Size::Px(w) = style.width {
        min = min.max(w);
        max = min;
    }
    (min, max)
}

pub(crate) fn layout(engine: &mut Engine<'_>, b: &LBox, table: &TableBox, avail: Avail) -> Laid {
    let style = Rc::clone(&b.style);
    let cols = columns(engine, table, &style);
    let (hs, vs) = table.spacing(&style);
    let (frame_left, frame_right) = table.frame(&style);
    let (frame_top, frame_bottom) = table.frame_block(&style);
    let gaps = if table.cols > 0 {
        hs * (table.cols + 1) as f64
    } else {
        0.0
    };
    let (min, max) = intrinsic(engine, table, &style);
    let cb = match avail {
        Avail::Definite(w) => Some(w),
        _ => None,
    };
    let margins = style.margin[LEFT].or_zero(cb) + style.margin[RIGHT].or_zero(cb);
    let width = match (style.width, avail) {
        (Size::Px(w), _) => w.max(min),
        (Size::Percent(p), Avail::Definite(a)) => lu_floor(a * p / 100.0).max(min),
        (_, Avail::Definite(a)) => max.min(min.max(a - margins)),
        (_, Avail::MinContent) => min,
        (_, Avail::MaxContent) => max,
    };
    let widths = distribute(&cols, (width - gaps - frame_left - frame_right).max(0.0));
    let mut col_x = Vec::with_capacity(table.cols + 1);
    let mut x = frame_left + hs;
    for w in &widths {
        col_x.push(x);
        x += w + hs;
    }
    let span_width = |cell: &Cell| -> f64 {
        widths[cell.col..cell.col + cell.colspan]
            .iter()
            .sum::<f64>()
            + hs * (cell.colspan - 1) as f64
    };

    // Lay the cells out at their column widths; rows take the tallest cell.
    let rows = table.rows.len();
    let mut laid_cells: Vec<Laid> = Vec::with_capacity(table.cells.len());
    let mut needed: Vec<f64> = Vec::with_capacity(table.cells.len());
    for cell in &table.cells {
        let laid = engine.layout_at_width(&cell.lbox, span_width(cell), None);
        let (top, bottom) = (
            cell.lbox.style.border[TOP].used()
                + cell.lbox.style.padding[TOP].or_zero(None).max(0.0),
            cell.lbox.style.border[BOTTOM].used()
                + cell.lbox.style.padding[BOTTOM].or_zero(None).max(0.0),
        );
        let specified = match cell.height {
            Size::Px(h) => h + top + bottom,
            _ => 0.0,
        };
        needed.push(laid.frag.h.max(specified));
        laid_cells.push(laid);
    }
    let mut heights = vec![0.0_f64; rows];
    for (r, row) in table.rows.iter().enumerate() {
        if let Size::Px(h) = row.height {
            heights[r] = h;
        }
    }
    // Cells aligned on their baseline share one in a row.
    let mut row_baseline = vec![0.0_f64; rows];
    for (cell, laid) in table.cells.iter().zip(&laid_cells) {
        if cell.valign == VAlign::Baseline && cell.rowspan == 1 {
            if let Some(base) = laid.first_baseline {
                row_baseline[cell.row] = row_baseline[cell.row].max(base);
            }
        }
    }
    for ((cell, laid), need) in table.cells.iter().zip(&laid_cells).zip(&needed) {
        if cell.rowspan == 1 {
            let mut need = *need;
            if cell.valign == VAlign::Baseline {
                if let Some(base) = laid.first_baseline {
                    need = need.max(row_baseline[cell.row] - base + laid.frag.h);
                }
            }
            heights[cell.row] = heights[cell.row].max(need);
        }
    }
    let mut spanning: Vec<(&Cell, f64)> = table
        .cells
        .iter()
        .zip(&needed)
        .filter(|(c, _)| c.rowspan > 1)
        .map(|(c, n)| (c, *n))
        .collect();
    spanning.sort_by_key(|(c, _)| c.rowspan);
    for (cell, need) in spanning {
        let range = cell.row..cell.row + cell.rowspan;
        let have: f64 = heights[range.clone()].iter().sum::<f64>() + vs * (cell.rowspan - 1) as f64;
        if need > have {
            let weights: Vec<f64> = heights[range.clone()].to_vec();
            for (h, add) in heights[range].iter_mut().zip(share(need - have, &weights)) {
                *h += add;
            }
        }
    }
    let row_gaps = if rows > 0 {
        vs * (rows + 1) as f64
    } else {
        0.0
    };
    let natural: f64 = heights.iter().sum::<f64>() + row_gaps + frame_top + frame_bottom;
    let specified_height = match style.height {
        Size::Px(h) => Some(h),
        Size::Percent(p) if table.in_root => engine.root_height.map(|h| lu_floor(h * p / 100.0)),
        _ => None,
    };
    let mut grid_height = natural;
    if let Some(h) = specified_height {
        if h > natural && rows > 0 {
            let weights = heights.clone();
            let total: f64 = heights.iter().sum::<f64>() + (h - natural);
            for (row, add) in heights.iter_mut().zip(share(h - natural, &weights)) {
                *row += add;
            }
            heights = snap_sizes(heights, total);
            grid_height = h;
        }
    }
    let mut row_y = Vec::with_capacity(rows);
    let mut y = frame_top + vs;
    for h in &heights {
        row_y.push(y);
        y += h + vs;
    }

    // Captions sit above the grid, as wide as the table.
    let mut children = Vec::new();
    let mut caption_height = 0.0;
    for caption in &table.captions {
        let mut laid = engine.layout_block_level(caption, width);
        laid.frag.y = caption_height + laid.margin_top.value();
        caption_height = laid.frag.y + laid.frag.h + laid.margin_bottom.value();
        children.push(laid.frag);
    }

    let mut grid_children = Vec::new();
    let mut first_baseline = None;
    for (cell, laid) in table.cells.iter().zip(laid_cells) {
        let cell_w = span_width(cell);
        let cell_h = heights[cell.row..cell.row + cell.rowspan]
            .iter()
            .sum::<f64>()
            + vs * (cell.rowspan - 1) as f64;
        let free = (cell_h - laid.frag.h).max(0.0);
        let dy = match cell.valign {
            VAlign::Top => 0.0,
            VAlign::Bottom => free,
            VAlign::Baseline => match laid.first_baseline {
                Some(base) if cell.rowspan == 1 => (row_baseline[cell.row] - base).clamp(0.0, free),
                _ => 0.0,
            },
            _ => lu_floor(free / 2.0),
        };
        let (cx, cy) = (col_x[cell.col], row_y[cell.row]);
        if first_baseline.is_none() {
            first_baseline = laid.first_baseline.map(|v| caption_height + cy + dy + v);
        }
        for under in &cell.under {
            grid_children.push(BoxFrag {
                x: cx,
                y: cy,
                w: cell_w,
                h: cell_h,
                style: Rc::clone(under),
                content: Content::Empty,
                marker: None,
                anonymous: false,
                border: [0.0; 4],
            });
        }
        let mut inner = laid.frag;
        let border = if table.collapsed.is_some() {
            [0.0; 4]
        } else {
            inner.border
        };
        inner.anonymous = true;
        inner.x = 0.0;
        inner.y = dy;
        grid_children.push(BoxFrag {
            x: cx,
            y: cy,
            w: cell_w,
            h: cell_h,
            style: Rc::clone(&cell.lbox.style),
            content: Content::Blocks(vec![inner]),
            marker: None,
            anonymous: false,
            border,
        });
    }
    let mut rules = Vec::new();
    if let Some(collapsed) = &table.collapsed {
        collapsed.rules(&col_x, &widths, &row_y, &heights, &mut rules);
    }
    let grid = BoxFrag {
        x: 0.0,
        y: caption_height,
        w: width,
        h: grid_height,
        border: if table.collapsed.is_some() {
            [0.0; 4]
        } else {
            [
                style.border[TOP].used(),
                style.border[RIGHT].used(),
                style.border[BOTTOM].used(),
                style.border[LEFT].used(),
            ]
        },
        style: Rc::clone(&style),
        content: Content::Table(grid_children, rules),
        marker: None,
        anonymous: false,
    };
    children.push(grid);
    let frag = BoxFrag {
        x: match cb {
            Some(cb) => block_x(&style, width, cb),
            None => 0.0,
        },
        y: 0.0,
        w: width,
        h: caption_height + grid_height,
        style: Rc::clone(&style),
        content: Content::Blocks(children),
        marker: None,
        anonymous: true,
        border: [0.0; 4],
    };
    Laid {
        frag,
        margin_top: Margins::of(style.margin[TOP].or_zero(cb)),
        margin_bottom: Margins::of(style.margin[BOTTOM].or_zero(cb)),
        through: false,
        first_baseline,
        last_baseline: first_baseline,
    }
}

impl Collapsed {
    /// The collapsed borders as filled rectangles centred on the grid lines,
    /// narrower ones first so that wider ones cover them where they meet.
    fn rules(
        &self,
        col_x: &[f64],
        widths: &[f64],
        row_y: &[f64],
        heights: &[f64],
        out: &mut Vec<(Rect, Rgba)>,
    ) {
        let (rows, cols) = (heights.len(), widths.len());
        if rows == 0 || cols == 0 {
            return;
        }
        let x_at = |boundary: usize| {
            if boundary < cols {
                col_x[boundary]
            } else {
                col_x[cols - 1] + widths[cols - 1]
            }
        };
        let y_at = |boundary: usize| {
            if boundary < rows {
                row_y[boundary]
            } else {
                row_y[rows - 1] + heights[rows - 1]
            }
        };
        let mut found: Vec<(f64, u8, Rect, Rgba)> = Vec::new();
        // How far a line reaches into a crossing: half the widest line crossing it.
        let cross_v = |r_boundary: usize, c_boundary: usize| -> f64 {
            let mut w: f64 = 0.0;
            if c_boundary > 0 {
                w = w.max(self.horizontal[r_boundary][c_boundary - 1].width);
            }
            if c_boundary < cols {
                w = w.max(self.horizontal[r_boundary][c_boundary].width);
            }
            w / 2.0
        };
        let cross_h = |r_boundary: usize, c_boundary: usize| -> f64 {
            let mut w: f64 = 0.0;
            if r_boundary > 0 {
                w = w.max(self.vertical[r_boundary - 1][c_boundary].width);
            }
            if r_boundary < rows {
                w = w.max(self.vertical[r_boundary][c_boundary].width);
            }
            w / 2.0
        };
        for (r, line) in self.vertical.iter().enumerate() {
            for (b, &e) in line.iter().enumerate() {
                if e.width <= 0.0 {
                    continue;
                }
                let (top, bottom) = (y_at(r) - cross_v(r, b), y_at(r + 1) + cross_v(r + 1, b));
                let rect = Rect::new(x_at(b) - e.width / 2.0, top, e.width, bottom - top);
                found.push((e.width, style_rank(e.style), rect, e.color));
            }
        }
        for (b, line) in self.horizontal.iter().enumerate() {
            for (c, &e) in line.iter().enumerate() {
                if e.width <= 0.0 {
                    continue;
                }
                let (left, right) = (x_at(c) - cross_h(b, c), x_at(c + 1) + cross_h(b, c + 1));
                let rect = Rect::new(left, y_at(b) - e.width / 2.0, right - left, e.width);
                found.push((e.width, style_rank(e.style), rect, e.color));
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        out.extend(found.into_iter().map(|(_, _, rect, color)| (rect, color)));
    }
}
