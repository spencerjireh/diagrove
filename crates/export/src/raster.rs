// Ported from jgraph/drawio src/main/webapp/js/diagramly/Editor.js
// (Editor.exportToCanvas, Graph.updateShadowFilter) and
// js/grapheditor/Editor.js (mxGraphView.createSvgGrid, getGridLineDistance) at
// 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! The PNG picture: background, grid, shadow and the display list.

use diagrove_render::tiny_skia::{self, Pixmap, PixmapPaint, Transform};
use diagrove_render::{RenderError, MAX_DIMENSION};

use crate::frame::{SHADOW_BLUR, SHADOW_OFFSET};
use crate::{ExportError, Job};

/// draw.io's export shadow colour and opacity (`svgShadowColor`, `svgShadowOpacity`).
pub(crate) const SHADOW_COLOR: [u8; 3] = [0x3d, 0x45, 0x74];
pub(crate) const SHADOW_OPACITY: f64 = 0.4;

/// Grid line colour in the light theme (`mxGraphView.defaultGridColor`) and the
/// number of minor steps per major line (`gridSteps`).
pub(crate) const GRID_COLOR: [u8; 3] = [0xe6, 0xe6, 0xe6];
pub(crate) const GRID_STEPS: u32 = 4;
const MIN_GRID_SIZE: f64 = 4.0;

pub(crate) fn png(job: &Job) -> Result<Vec<u8>, ExportError> {
    let (w, h) = job.frame.png_size;
    if w == 0 || h == 0 || w > MAX_DIMENSION || h > MAX_DIMENSION {
        return Err(RenderError::TooLarge {
            width: w.into(),
            height: h.into(),
        }
        .into());
    }
    let too_large = || {
        ExportError::from(RenderError::TooLarge {
            width: w.into(),
            height: h.into(),
        })
    };
    let mut out = Pixmap::new(w, h).ok_or_else(too_large)?;
    if let Some(c) = job.background {
        out.fill(tiny_skia::Color::from_rgba8(c.r, c.g, c.b, c.a));
    }
    if job.options.grid {
        paint_grid(&mut out, job);
    }
    let scale = job.frame.scale;
    let origin = job.frame.png_origin;
    let keep = |item: &diagrove_scene::Item| job.keeps(&item.element);
    if job.shadow {
        let mut content = Pixmap::new(w, h).ok_or_else(too_large)?;
        diagrove_render::paint_into(&mut content, &job.scene, scale, origin, &keep)?;
        let shadow = shadow_of(&content, scale);
        let paint = PixmapPaint::default();
        out.draw_pixmap(0, 0, shadow.as_ref(), &paint, Transform::identity(), None);
        out.draw_pixmap(0, 0, content.as_ref(), &paint, Transform::identity(), None);
    } else {
        diagrove_render::paint_into(&mut out, &job.scene, scale, origin, &keep)?;
    }
    out.encode_png()
        .map_err(|e| RenderError::Encode(e.to_string()).into())
}

/// The distance between grid lines at scale 1 (`getGridLineDistance` with the
/// classic grid): the page's grid size, doubled until it is at least 4.
pub(crate) fn grid_distance(page: &diagrove_model::Page) -> f64 {
    let size = page
        .passthrough
        .iter()
        .find(|(k, _)| k == "gridSize")
        .and_then(|(_, v)| v.trim().parse::<f64>().ok())
        .unwrap_or(10.0);
    let mut d = if size > 0.0 && size.is_finite() {
        size
    } else {
        MIN_GRID_SIZE
    };
    while d < MIN_GRID_SIZE {
        d *= 2.0;
    }
    d
}

/// Paints the grid as `exportToCanvas` does: tiles of `gridSteps` cells starting at
/// the diagram origin, lines one unit wide scaled with the picture, minor lines at
/// 20% opacity.
fn paint_grid(pixmap: &mut Pixmap, job: &Job) {
    let scale = job.frame.scale;
    let d = grid_distance(job.page) * scale;
    let phase = d * f64::from(GRID_STEPS);
    if !(phase.is_finite() && phase > 0.0) {
        return;
    }
    let (w, h) = (f64::from(pixmap.width()), f64::from(pixmap.height()));
    // The pixel where page point (0, 0) is drawn.
    let ox = -job.frame.png_origin.0 * scale;
    let oy = -job.frame.png_origin.1 * scale;
    let start = |o: f64| -(phase - o.rem_euclid(phase)).round();
    let (x0, y0) = (start(ox), start(oy));
    let [r, g, b] = GRID_COLOR;
    let mut minor = tiny_skia::Paint::default();
    minor.set_color_rgba8(r, g, b, 51);
    minor.anti_alias = true;
    let mut major = minor.clone();
    major.set_color_rgba8(r, g, b, 255);
    let half = scale / 2.0;
    let mut lines = |horizontal: bool, from: f64, to: f64| {
        let mut n = 0u32;
        loop {
            let at = from + f64::from(n) * d;
            if at - half > to {
                break;
            }
            let paint = if n % GRID_STEPS == 0 { &major } else { &minor };
            let rect = if horizontal {
                tiny_skia::Rect::from_xywh(0.0, (at - half) as f32, w as f32, scale as f32)
            } else {
                tiny_skia::Rect::from_xywh((at - half) as f32, 0.0, scale as f32, h as f32)
            };
            if let Some(rect) = rect {
                pixmap.fill_rect(rect, paint, Transform::identity(), None);
            }
            n += 1;
            if n > 1_000_000 {
                break;
            }
        }
    };
    lines(false, x0, w);
    lines(true, y0, h);
}

/// The shadow of `content`: its coverage, moved by `svgShadowSize` and blurred by
/// `svgShadowBlur` (CSS `drop-shadow`, whose blur radius is twice the standard
/// deviation), in the shadow colour.
fn shadow_of(content: &Pixmap, scale: f64) -> Pixmap {
    let (w, h) = (content.width() as usize, content.height() as usize);
    let alpha: Vec<f32> = content
        .pixels()
        .iter()
        .map(|p| f32::from(p.alpha()) / 255.0)
        .collect();
    let sigma = SHADOW_BLUR / 2.0 * scale;
    let blurred = blur(&alpha, w, h, sigma);
    let off = SHADOW_OFFSET * scale;
    let mut data = vec![0u8; w * h * 4];
    let [r, g, b] = SHADOW_COLOR;
    for y in 0..h {
        for x in 0..w {
            let a = sample(&blurred, w, h, x as f64 - off, y as f64 - off);
            let a = (a as f64 * SHADOW_OPACITY).clamp(0.0, 1.0);
            let i = (y * w + x) * 4;
            let premul = |c: u8| (f64::from(c) * a).round() as u8;
            data[i] = premul(r);
            data[i + 1] = premul(g);
            data[i + 2] = premul(b);
            data[i + 3] = (a * 255.0).round() as u8;
        }
    }
    tiny_skia::IntSize::from_wh(w as u32, h as u32)
        .and_then(|size| Pixmap::from_vec(data, size))
        .unwrap_or_else(|| content.clone())
}

/// Bilinear sample with zero outside.
fn sample(v: &[f32], w: usize, h: usize, x: f64, y: f64) -> f32 {
    let (fx, fy) = (x.floor(), y.floor());
    let (tx, ty) = ((x - fx) as f32, (y - fy) as f32);
    let at = |xi: f64, yi: f64| -> f32 {
        if xi < 0.0 || yi < 0.0 || xi >= w as f64 || yi >= h as f64 {
            0.0
        } else {
            v[yi as usize * w + xi as usize]
        }
    };
    let top = at(fx, fy) * (1.0 - tx) + at(fx + 1.0, fy) * tx;
    let bottom = at(fx, fy + 1.0) * (1.0 - tx) + at(fx + 1.0, fy + 1.0) * tx;
    top * (1.0 - ty) + bottom * ty
}

/// Separable Gaussian blur with zero outside the image.
fn blur(v: &[f32], w: usize, h: usize, sigma: f64) -> Vec<f32> {
    if sigma.is_nan() || sigma <= 0.0 {
        return v.to_vec();
    }
    let radius = (3.0 * sigma).ceil() as isize;
    let kernel: Vec<f32> = (-radius..=radius)
        .map(|i| (-(i as f64).powi(2) / (2.0 * sigma * sigma)).exp() as f32)
        .collect();
    let sum: f32 = kernel.iter().sum();
    let kernel: Vec<f32> = kernel.iter().map(|k| k / sum).collect();
    let pass = |src: &[f32], horizontal: bool| -> Vec<f32> {
        let mut dst = vec![0f32; src.len()];
        for y in 0..h {
            for x in 0..w {
                let mut acc = 0f32;
                for (k, weight) in kernel.iter().enumerate() {
                    let d = k as isize - radius;
                    let (sx, sy) = if horizontal {
                        (x as isize + d, y as isize)
                    } else {
                        (x as isize, y as isize + d)
                    };
                    if sx >= 0 && sy >= 0 && (sx as usize) < w && (sy as usize) < h {
                        acc += src[sy as usize * w + sx as usize] * weight;
                    }
                }
                dst[y * w + x] = acc;
            }
        }
        dst
    };
    let once = pass(v, true);
    pass(&once, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_keeps_mass_and_spreads() {
        let mut v = vec![0f32; 81];
        v[40] = 1.0;
        let b = blur(&v, 9, 9, 0.85);
        let total: f32 = b.iter().sum();
        assert!((total - 1.0).abs() < 1e-3);
        assert!(b[40] < 1.0 && b[39] > 0.0 && b[41] > 0.0);
    }

    #[test]
    fn grid_distance_doubles_small_sizes() {
        let mut page = diagrove_model::Page::default();
        assert_eq!(grid_distance(&page), 10.0);
        page.passthrough = vec![("gridSize".into(), "1.5".into())];
        assert_eq!(grid_distance(&page), 6.0);
        page.passthrough = vec![("gridSize".into(), "0".into())];
        assert_eq!(grid_distance(&page), 4.0);
    }
}
