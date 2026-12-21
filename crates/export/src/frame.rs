// Ported from jgraph/drawio src/main/webapp/js/grapheditor/Graph.js
// (Graph.prototype.getSvg), js/diagramly/Editor.js (Editor.exportToCanvas,
// Graph.addSvgShadow) and js/export.js at
// 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Size and placement of the exported picture.

use std::collections::HashSet;

use diagrove_geom::Rect;
use diagrove_model::Page;
use diagrove_scene::Scene;

use crate::{ExportError, Frame, Options};

/// Offset and blur of draw.io's export shadow (`svgShadowSize`, `svgShadowBlur`):
/// the image grows by `ceil(3 * 1.7)` (`addSvgShadow`).
pub(crate) const SHADOW_OFFSET: f64 = 3.0;
pub(crate) const SHADOW_BLUR: f64 = 1.7;
const SHADOW_GROWTH: f64 = 6.0;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Geometry {
    pub scale: f64,
    /// PNG size in pixels.
    pub png_size: (u32, u32),
    /// The page point drawn at pixel (0, 0) of the PNG: pixel = (p - origin) * scale.
    pub png_origin: (f64, f64),
    /// SVG size in output units.
    pub svg_size: (f64, f64),
    /// SVG output coordinate of page point p: p * scale + translate.
    pub svg_translate: (f64, f64),
}

/// Rounding as `mxUtils.unscale` does before a floor: removes the error of a
/// multiplication so that `floor(2.9999999)` is 3.
fn clean(v: f64) -> f64 {
    (v * 1e8).round() / 1e8
}

impl Geometry {
    pub(crate) fn new(
        scene: &Scene,
        page: &Page,
        options: &Options,
        painted: Option<&HashSet<String>>,
        shadow: bool,
    ) -> Result<Geometry, ExportError> {
        let _ = page;
        let graph = scene.graph_bounds.ok_or(ExportError::Empty)?;
        let bounds = match (&options.selection, options.crop) {
            (Some(ids), true) => {
                let ids: HashSet<&str> = ids.iter().map(String::as_str).collect();
                scene
                    .cells
                    .iter()
                    .filter(|c| ids.contains(c.element.as_str()))
                    .map(|c| c.rect)
                    .reduce(|a, b| a.union(&b))
                    .ok_or(ExportError::Empty)?
            }
            _ => graph,
        };
        // The painted extent of shapes drawn half a pixel off (getSvg): their
        // bounding box moved by the offset, for the cells that are painted.
        let extended = |unit: f64| {
            scene
                .cells
                .iter()
                .filter(|c| c.offset != 0.0)
                .filter(|c| painted.is_none_or(|set| set.contains(&c.element)))
                .fold(bounds, |acc, c| {
                    let dt = c.offset / unit;
                    acc.union(&Rect::new(
                        c.rect.x + dt,
                        c.rect.y + dt,
                        c.rect.width,
                        c.rect.height,
                    ))
                })
        };
        Ok(Self::compute(
            bounds,
            extended(1.0),
            extended(options.scale),
            options,
            shadow,
        ))
    }

    /// The frame of a page with nothing drawn: draw.io's bounds of an empty graph
    /// are an empty rectangle at the origin.
    pub(crate) fn unit(options: &Options) -> Geometry {
        let zero = Rect::new(0.0, 0.0, 0.0, 0.0);
        let shadow = options.shadow.unwrap_or(false);
        Self::compute(zero, zero, zero, options, shadow)
    }

    fn compute(
        bounds: Rect,
        extended_png: Rect,
        extended_svg: Rect,
        options: &Options,
        shadow: bool,
    ) -> Geometry {
        let s = options.scale;
        let b = options.border;
        let shadow_png = if shadow {
            SHADOW_GROWTH + if b == 0.0 { 5.0 } else { 0.0 }
        } else {
            0.0
        };

        let (png_size, png_origin) = match options.frame {
            Frame::Dialog => {
                // getSvg at scale 1, then drawn on a canvas at the scale.
                let w = (extended_png.width.ceil() + 2.0 * b).max(1.0) + shadow_png;
                let h = (extended_png.height.ceil() + 2.0 * b).max(1.0) + shadow_png;
                let dx = clean(b - bounds.x).floor();
                let dy = clean(b - bounds.y).floor();
                (
                    (pixels(clean(w * s).ceil()), pixels(clean(h * s).ceil())),
                    (-dx, -dy),
                )
            }
            Frame::Cli => {
                // export.js: the view is scaled by s and moved by
                // floor(border - floor(x)); the page is as large as the bounds
                // plus a border on the far side and one pixel.
                let tx = (b - bounds.x.floor()).floor();
                let ty = (b - bounds.y.floor()).floor();
                let x = (bounds.x + tx) * s;
                let y = (bounds.y + ty) * s;
                let mut w = clean(clean(bounds.width * s + b * s).ceil() + 1.0 + x).ceil();
                let mut h = clean(clean(bounds.height * s + b * s).ceil() + 1.0 + y).ceil();
                if w <= 1.0 && h <= 1.0 {
                    w = 2.0;
                    h = 2.0;
                }
                ((pixels(w), pixels(h)), (-tx, -ty))
            }
        };

        let shadow_svg = if shadow { SHADOW_GROWTH } else { 0.0 };
        let svg_w = (clean(extended_svg.width * s).ceil() + 2.0 * b).max(1.0) + shadow_svg;
        let svg_h = (clean(extended_svg.height * s).ceil() + 2.0 * b).max(1.0) + shadow_svg;
        let svg_translate = (
            clean(b - bounds.x * s).floor(),
            clean(b - bounds.y * s).floor(),
        );

        Geometry {
            scale: s,
            png_size,
            png_origin,
            svg_size: (svg_w, svg_h),
            svg_translate,
        }
    }
}

/// A pixel count; values beyond `u32` are clamped and caught by the size check.
fn pixels(v: f64) -> u32 {
    if v.is_finite() && v > 0.0 {
        v.min(f64::from(u32::MAX)) as u32
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geometry(bounds: Rect, options: &Options, shadow: bool) -> Geometry {
        Geometry::compute(bounds, bounds, bounds, options, shadow)
    }

    #[test]
    fn cli_frame_at_scale_one_matches_the_scene_bounds() {
        // diagrove render (export.js): floor the origin, ceil the size, one pixel more.
        let b = Rect::new(20.5, 10.25, 100.25, 40.0);
        let g = geometry(
            b,
            &Options {
                frame: Frame::Cli,
                ..Options::default()
            },
            false,
        );
        assert_eq!(g.png_origin, (20.0, 10.0));
        assert_eq!(g.png_size, (103, 42));
    }

    #[test]
    fn cli_border_grows_with_the_scale() {
        let b = Rect::new(20.0, 10.0, 100.0, 40.0);
        let options = Options {
            frame: Frame::Cli,
            scale: 2.0,
            border: 10.0,
            ..Options::default()
        };
        let g = geometry(b, &options, false);
        // translate floor(10 - 20) = -10: page point 20 is at pixel (20 - 10) * 2.
        assert_eq!(g.png_origin, (10.0, 0.0));
        // x = 20 px; width ceil(200 + 20) + 1 + 20.
        assert_eq!(g.png_size, (241, 121));
    }

    #[test]
    fn dialog_frame() {
        let b = Rect::new(20.5, 10.0, 100.25, 40.0);
        let g = geometry(
            b,
            &Options {
                border: 10.0,
                ..Options::default()
            },
            false,
        );
        assert_eq!(g.png_origin, (11.0, 0.0));
        assert_eq!(g.png_size, (121, 60));
        let g = geometry(
            b,
            &Options {
                border: 10.0,
                scale: 2.0,
                ..Options::default()
            },
            false,
        );
        // The border is scaled with the picture on the canvas.
        assert_eq!(g.png_size, (242, 120));
        assert_eq!(g.svg_size, (221.0, 100.0));
        assert_eq!(g.svg_translate, (-31.0, -10.0));
    }

    #[test]
    fn shadow_grows_the_picture() {
        let b = Rect::new(0.0, 0.0, 10.0, 10.0);
        let g = geometry(b, &Options::default(), true);
        assert_eq!(g.png_size, (21, 21));
        assert_eq!(g.svg_size, (16.0, 16.0));
        let g = geometry(
            b,
            &Options {
                border: 1.0,
                ..Options::default()
            },
            true,
        );
        assert_eq!(g.png_size, (18, 18));
    }

    #[test]
    fn empty_page_is_one_pixel() {
        let g = Geometry::unit(&Options::default());
        assert_eq!(g.png_size, (1, 1));
        assert_eq!(g.svg_size, (1.0, 1.0));
    }
}
