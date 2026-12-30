// Ported from jgraph/drawio src/main/webapp/js/grapheditor/Graph.js
// (Graph.prototype.getSvg, Graph.createSvgNode, Graph.createSvgWithViews,
// Graph.getSvgViewIds, Graph.getSvgViewName, Graph.getSvgViewIdOfId,
// Graph.xmlDeclaration, Graph.svgDoctype), js/diagramly/Editor.js
// (Graph.addSvgShadow, Graph.updateShadowFilter) and js/diagramly/EditorUi.js
// (EditorUi.exportSvg) at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! The SVG document.

use std::collections::HashSet;
use std::fmt::Write as _;

use diagrove_render::svg_number as num;

use crate::frame::{SHADOW_BLUR, SHADOW_OFFSET};
use crate::raster::{grid_distance, GRID_COLOR, GRID_STEPS, SHADOW_COLOR, SHADOW_OPACITY};
use crate::Job;

const XML_DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>";
const DOCTYPE: &str = "<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \
     \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">";
/// Vertical space between the pages of an SVG with views (`Graph.svgViewSpacing`).
const VIEW_SPACING: f64 = 20.0;

/// A single page.
pub(crate) fn document(job: &Job, content: Option<&str>) -> String {
    let (w, h) = job.frame.svg_size;
    let mut out = header();
    out.push_str(&root_open(
        0.0,
        0.0,
        w,
        h,
        job.background_css().as_deref(),
        content,
        None,
    ));
    out.push('\n');
    body(&mut out, job, "diagrove-svg");
    out.push_str("</svg>\n");
    out
}

/// What [`document`] writes between the root element's tags.
pub(crate) fn body_text(job: &Job) -> String {
    let mut out = String::new();
    body(&mut out, job, "diagrove-svg");
    out
}

/// Every page, as `Graph.createSvgWithViews`: the pages stacked top to bottom
/// with `svgViewSpacing` between them, each a nested `<svg class="gePageN">` that
/// is shown alone, the page `index` by default and another when one of its views
/// (`#name`, `#id` or `#page-N`) is the URL fragment.
pub(crate) fn document_with_views(jobs: &[Job], index: usize, content: Option<&str>) -> String {
    let mut bounds = Vec::new();
    let mut y = 0.0;
    for job in jobs {
        let (w, h) = job.frame.svg_size;
        bounds.push((0.0, y, w, h));
        y += h + VIEW_SPACING;
    }
    let ids = view_ids(jobs);
    let root_id = "ge-svg-diagrove";
    let (x0, y0, w0, h0) = bounds[index];
    let mut out = header();
    out.push_str(&root_open(x0, y0, w0, h0, None, content, Some(root_id)));
    out.push('\n');

    let views = ids.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let shown: Vec<String> = (0..views)
        .map(|i| format!("#{root_id}>view:target+{}svg", "view+".repeat(i)))
        .collect();
    let _ = writeln!(
        out,
        "<style>#{root_id}>svg:not(.gePage{index}){{display:none;}}\n\
         #{root_id}:has(>view:target){{--ge-default-page:none;}}\n\
         #{root_id}>.gePage{index}{{display:var(--ge-default-page,inline);}}\n\
         {}{{display:inline;}}\n\
         #{root_id} svg svg,#{root_id} use{{--ge-default-page:initial;}}</style>",
        shown.join(",")
    );
    for (i, job) in jobs.iter().enumerate() {
        let (x, y, w, h) = bounds[i];
        for id in &ids[i] {
            let _ = writeln!(
                out,
                "<view id=\"{}\" viewBox=\"{} {} {} {}\"/>",
                escape(id),
                num(x),
                num(y),
                num(w),
                num(h)
            );
        }
        let mut page_root = root_open(0.0, 0.0, w, h, job.background_css().as_deref(), None, None);
        // Nested: no namespace declarations, a class and a position.
        page_root = page_root.replacen(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" version=\"1.1\"",
            &format!("<svg class=\"gePage{i}\" x=\"{}\" y=\"{}\"", num(x), num(y)),
            1,
        );
        out.push_str(&page_root);
        out.push('\n');
        body(&mut out, job, &format!("diagrove-svg-{i}"));
        out.push_str("</svg>\n");
    }
    out.push_str("</svg>\n");
    out
}

fn header() -> String {
    format!("{XML_DECLARATION}\n{DOCTYPE}\n")
}

/// The root element as `Graph.createSvgNode` makes it, with `content` last as
/// `exportSvg` sets it.
fn root_open(
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    background: Option<&str>,
    content: Option<&str>,
    id: Option<&str>,
) -> String {
    let mut out = String::from(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" version=\"1.1\"",
    );
    let _ = write!(
        out,
        " width=\"{w}px\" height=\"{h}px\" viewBox=\"{x} {y} {w} {h}\"",
        w = num(w),
        h = num(h),
        x = num(x),
        y = num(y),
    );
    if let Some(bg) = background {
        let _ = write!(out, " style=\"background: {bg}; background-color: {bg};\"");
    }
    if let Some(id) = id {
        let _ = write!(out, " id=\"{}\"", escape(id));
    }
    if let Some(content) = content {
        let _ = write!(out, " content=\"{}\"", escape(content));
    }
    out.push('>');
    out
}

impl Job<'_> {
    fn background_css(&self) -> Option<String> {
        self.background
            .map(|c| format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b))
    }
}

/// Background rectangle, grid, then the drawing in a group, as `getSvg` orders
/// them; the shadow is a filter on the outer group (`addSvgShadow`).
fn body(out: &mut String, job: &Job, id_prefix: &str) {
    let s = job.frame.scale;
    let (tx, ty) = job.frame.svg_translate;
    if let Some(bg) = job.background_css() {
        let _ = writeln!(
            out,
            "<rect fill=\"{bg}\" width=\"100%\" height=\"100%\" x=\"0\" y=\"0\" style=\"fill: {bg};\"/>"
        );
    }
    if job.options.grid {
        let minor = grid_distance(job.page) * s;
        let phase = minor * f64::from(GRID_STEPS);
        let mut d = Vec::new();
        for i in 1..GRID_STEPS {
            let pos = num(f64::from(i) * minor);
            let p = num(phase);
            d.push(format!("M 0 {pos} L {p} {pos} M {pos} 0 L {pos} {p}"));
        }
        let [r, g, b] = GRID_COLOR;
        let color = format!("#{r:02x}{g:02x}{b:02x}");
        let _ = writeln!(
            out,
            "<defs><pattern id=\"{id_prefix}-grid\" patternUnits=\"userSpaceOnUse\" width=\"{p}\" height=\"{p}\" x=\"{x}\" y=\"{y}\">\
             <path d=\"{d}\" fill=\"none\" stroke=\"{color}\" opacity=\"0.2\" stroke-width=\"{sw}\"/>\
             <path d=\"M {p} 0 L 0 0 0 {p}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"{sw}\"/>\
             </pattern></defs>\n<rect width=\"100%\" height=\"100%\" fill=\"url(#{id_prefix}-grid)\"/>",
            p = num(phase),
            x = num(tx.rem_euclid(phase)),
            y = num(ty.rem_euclid(phase)),
            d = d.join(" "),
            sw = num(s),
        );
    }
    if job.shadow {
        let [r, g, b] = SHADOW_COLOR;
        let _ = writeln!(
            out,
            "<g style=\"filter: drop-shadow({o}px {o}px {blur}px rgba({r}, {g}, {b}, {a}));\">",
            o = num(SHADOW_OFFSET),
            blur = num(SHADOW_BLUR),
            a = SHADOW_OPACITY,
        );
    } else {
        out.push_str("<g>\n");
    }
    let _ = writeln!(
        out,
        "<g transform=\"matrix({s} 0 0 {s} {tx} {ty})\">",
        s = svg_scale(s),
        tx = num(tx),
        ty = num(ty),
    );
    diagrove_render::svg_items(out, &job.scene, &|item| job.keeps(&item.element));
    out.push_str("</g>\n</g>\n");
}

/// The scale in full precision (two decimals are not enough for a transform).
fn svg_scale(s: f64) -> String {
    let text = format!("{s}");
    if text.contains('e') {
        format!("{s:.12}")
    } else {
        text
    }
}

/// View IDs of the pages (`Graph.getSvgViewIds`): the cleaned name of each page,
/// then its cleaned ID, then `page-N`, each used once.
fn view_ids(jobs: &[Job]) -> Vec<Vec<String>> {
    let mut used = HashSet::new();
    let mut result: Vec<Vec<String>> = vec![Vec::new(); jobs.len()];
    let mut add = |ids: &mut Vec<String>, id: String| {
        if !id.is_empty() && used.insert(id.clone()) {
            ids.push(id);
        }
    };
    for (i, job) in jobs.iter().enumerate() {
        add(&mut result[i], view_name(&job.page.name));
    }
    for (i, job) in jobs.iter().enumerate() {
        let id: String = job
            .page
            .id
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        add(&mut result[i], id);
    }
    for (i, ids) in result.iter_mut().enumerate() {
        let mut j = 0;
        while ids.is_empty() {
            let id = if j > 0 {
                format!("page-{}-{j}", i + 1)
            } else {
                format!("page-{}", i + 1)
            };
            add(ids, id);
            j += 1;
        }
    }
    result
}

/// `Graph.getSvgViewName`: runs of characters other than word characters, dashes
/// and non-ASCII characters of XML become one dash; dashes at the ends are trimmed.
fn view_name(name: &str) -> String {
    let keep = |c: char| {
        !c.is_whitespace()
            && (c.is_ascii_alphanumeric()
                || c == '_'
                || c == '-'
                || ('\u{a1}'..='\u{d7ff}').contains(&c)
                || ('\u{e000}'..='\u{fffd}').contains(&c))
    };
    let mut out = String::new();
    let mut in_run = false;
    for c in name.chars() {
        if keep(c) {
            out.push(c);
            in_run = false;
        } else if !in_run {
            out.push('-');
            in_run = true;
        }
    }
    out.trim_matches('-').to_owned()
}

/// Attribute value escaping as the browser's XML serialiser writes it.
pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#9;"),
            // Not representable in XML 1.0.
            c if (c < ' ') || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_names_are_cleaned() {
        assert_eq!(view_name("Page 1"), "Page-1");
        assert_eq!(view_name("  a  /  b--"), "a-b");
        assert_eq!(view_name("Été"), "Été");
        assert_eq!(view_name("!!!"), "");
    }

    #[test]
    fn escaping() {
        assert_eq!(
            escape("<a b=\"c\">\n&\u{1}"),
            "&lt;a b=&quot;c&quot;&gt;&#10;&amp;"
        );
    }
}
