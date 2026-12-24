//! Pictures of a page for the agent API (09 "Pages": the image route; the export
//! route): the display list of `diagrove-scene` drawn by `diagrove-render`, as the
//! viewer draws it, cut to a box.

use super::elements;
use crate::error::{ApiError, ApiResult};
use diagrove_geom::Rect;
use diagrove_model::Page;
use diagrove_render::{PngOptions, Raster, RenderError};
use diagrove_scene::Scene;
use diagrove_text::Fonts;
use std::sync::OnceLock;

/// Most pixels in one picture.
pub const MAX_PIXELS: u64 = 16_000_000;
pub const SCALE_MIN: f64 = 0.1;
pub const SCALE_MAX: f64 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Svg,
}

impl Format {
    pub fn mime(self) -> &'static str {
        match self {
            Format::Png => "image/png",
            Format::Svg => "image/svg+xml",
        }
    }
}

/// What part of the page the picture shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Crop {
    /// Everything drawn.
    Page,
    /// The box of these elements.
    Ids(Vec<String>),
    /// This box in page coordinates.
    Region(Rect),
}

pub fn fonts() -> &'static Fonts {
    static FONTS: OnceLock<Fonts> = OnceLock::new();
    FONTS.get_or_init(Fonts::bundled)
}

/// The box of everything drawn on the page; `None` for an empty page.
pub fn page_bounds(page: &Page) -> Option<Rect> {
    diagrove_scene::build(page, fonts()).graph_bounds
}

/// `scale` of the image and export routes: 0.1 to 4, default 1.
pub fn parse_scale(s: Option<&str>) -> ApiResult<f64> {
    let Some(s) = s else {
        return Ok(1.0);
    };
    match s.parse::<f64>() {
        Ok(v) if v.is_finite() && (SCALE_MIN..=SCALE_MAX).contains(&v) => Ok(v),
        _ => Err(ApiError::bad_request(
            "scale must be a number from 0.1 to 4",
        )),
    }
}

/// `region=x,y,w,h`: four finite numbers, the size not negative.
pub fn parse_region(s: &str) -> ApiResult<Rect> {
    let bad = || ApiError::bad_request("region must be x,y,w,h with a size of at least 0");
    let n: Vec<f64> = s
        .split(',')
        .map(|p| p.trim().parse::<f64>().map_err(|_| bad()))
        .collect::<ApiResult<_>>()?;
    match n[..] {
        [x, y, w, h] if n.iter().all(|v| v.is_finite()) && w >= 0.0 && h >= 0.0 => {
            Ok(Rect::new(x, y, w, h))
        }
        _ => Err(bad()),
    }
}

/// `ids=a,b`: at least one id.
pub fn parse_ids(s: &str) -> ApiResult<Vec<String>> {
    let ids: Vec<String> = s
        .split(',')
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect();
    if ids.is_empty() {
        return Err(ApiError::bad_request("ids must name at least one element"));
    }
    Ok(ids)
}

fn empty(format: Format) -> ApiResult<Vec<u8>> {
    match format {
        Format::Png => Raster {
            width: 1,
            height: 1,
            data: vec![0; 4],
        }
        .encode_png()
        .map_err(|e| {
            tracing::error!(error = %e, "encoding an empty picture");
            ApiError::internal()
        }),
        Format::Svg => Ok(
            b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1\" height=\"1\" viewBox=\"0 0 1 1\">\n</svg>\n"
                .to_vec(),
        ),
    }
}

/// The page's background colour for a PNG: the page setting, white without one (as
/// the viewer shows the page).
fn background(page: &Page) -> [u8; 4] {
    page.settings
        .background
        .as_deref()
        .and_then(diagrove_style::Color::parse)
        .map_or([255, 255, 255, 255], |c| [c.r, c.g, c.b, c.a])
}

/// The picture of `page`. An unknown id is 404; a picture over the pixel cap is 413;
/// an empty page or box is a 1 by 1 transparent picture. Blocking: call it off the
/// async threads.
pub fn render(page: &Page, format: Format, scale: f64, crop: &Crop) -> ApiResult<Vec<u8>> {
    let scale = match format {
        Format::Png => scale,
        Format::Svg => 1.0,
    };
    let mut scene: Scene = diagrove_scene::build(page, fonts());
    let area = match crop {
        Crop::Page => scene.graph_bounds,
        Crop::Region(r) => Some(*r),
        Crop::Ids(ids) => {
            let mut area: Option<Rect> = None;
            for id in ids {
                let e = page.get(id).ok_or_else(ApiError::not_found)?;
                if let Some(b) = elements::bounds(page, e) {
                    area = Some(area.map_or(b, |a| a.union(&b)));
                }
            }
            area
        }
    };
    let Some(area) = area.filter(|a| a.width > 0.0 && a.height > 0.0) else {
        return empty(format);
    };
    let (w, h) = ((area.width * scale).ceil(), (area.height * scale).ceil());
    if !(w.is_finite() && h.is_finite()) || w * h > MAX_PIXELS as f64 {
        return Err(ApiError::too_large(format!(
            "the picture would be {w} by {h} pixels, over {MAX_PIXELS} pixels"
        )));
    }
    scene.bounds = area;
    match format {
        Format::Svg => Ok(diagrove_render::to_svg(&scene).into_bytes()),
        Format::Png => {
            let options = PngOptions {
                scale,
                background: Some(background(page)),
            };
            match diagrove_render::to_png(&scene, options) {
                Ok(png) => Ok(png),
                Err(RenderError::Empty) => empty(format),
                Err(e @ RenderError::TooLarge { .. }) => Err(ApiError::too_large(e.to_string())),
                Err(e) => {
                    tracing::error!(error = %e, "rendering a page");
                    Err(ApiError::internal())
                }
            }
        }
    }
}
