// Ported from jgraph/drawio src/main/webapp/js/diagramly/EditorUi.js
// (exportImage, exportSvg, getFileData, getXmlFileData, createFileData,
// getPngFileProperties), js/diagramly/Menus.js (actions exportPng, exportSvg)
// and js/export.js at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! SVG and PNG export of a document with draw.io's export options, including the
//! editable forms that carry a copy of the diagram
//! (docs/specs/05-rendering-and-text.md, "Image export").
//!
//! The picture is the display list of `diagrove-scene`, drawn by `diagrove-render`.
//! What this crate adds is what draw.io's export dialogs and command line add
//! around it: the frame (crop, border, scale), the background, the shadow, the
//! grid, the selection, several pages in one SVG, and the diagram copy written
//! with [`diagrove_compat_drawio::embed`]. Nothing here touches the file system, so
//! the crate builds for the browser.

mod copy;
mod frame;
mod raster;
mod svg;

use std::collections::HashSet;

use diagrove_model::{Document, Page};
use diagrove_scene::Scene;
use diagrove_text::Fonts;

pub use copy::diagram_copy;
pub use diagrove_compat_drawio::embed::PngChunk;

/// Which of draw.io's two export paths decides the size of the picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Frame {
    /// The editor's export dialogs (`Graph.getSvg`, `Editor.exportToCanvas`): the
    /// border is in units of the picture before scaling, the crop is on the cells'
    /// painted bounds.
    #[default]
    Dialog,
    /// draw.io's command line and export server (`js/export.js`): one extra pixel
    /// right and below, and the border of a PNG grows with the scale. For SVG the
    /// two paths are the same.
    Cli,
}

/// A copy of the diagram written into the image, so that draw.io and Diagrove open
/// the image as the diagram ("Include a copy of my diagram").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Embed {
    /// All pages of the file (draw.io's default), or only the exported page.
    pub all_pages: bool,
    /// The PNG chunk to write; draw.io's dialog writes `tEXt`.
    pub chunk: PngChunk,
    /// The `host` attribute of the copy's `<mxfile>` (draw.io writes the host name
    /// of the page it runs on).
    pub host: String,
}

impl Default for Embed {
    fn default() -> Self {
        Embed {
            all_pages: true,
            chunk: PngChunk::Text,
            host: "diagrove".to_owned(),
        }
    }
}

/// Export options, named as in draw.io's export dialogs.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// Zoom: 1 is 100%.
    pub scale: f64,
    /// Border width around the drawing.
    pub border: f64,
    /// Transparent background instead of the page background (white if the page
    /// has none).
    pub transparent: bool,
    /// Shadow under the drawing; `None` takes the page's own setting, as the
    /// dialog's default does.
    pub shadow: Option<bool>,
    /// The page grid behind the drawing.
    pub grid: bool,
    /// A copy of the diagram in the file.
    pub embed: Option<Embed>,
    /// Selection Only: the IDs of the cells to export (with everything below
    /// them). The copy holds those cells alone, as draw.io's does.
    pub selection: Option<Vec<String>>,
    /// With a selection: crop to it (draw.io's default) or keep the size of the
    /// whole diagram.
    pub crop: bool,
    /// SVG only: every page of the file in one image, the exported page shown and
    /// the others reachable as SVG views (`#page-name`).
    pub all_pages: bool,
    /// PNG only: dots per inch recorded in a `pHYs` chunk. draw.io writes it when
    /// the DPI is not 100.
    pub dpi: Option<f64>,
    pub frame: Frame,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            scale: 1.0,
            border: 0.0,
            transparent: false,
            shadow: None,
            grid: false,
            embed: None,
            selection: None,
            crop: true,
            all_pages: false,
            dpi: None,
            frame: Frame::Dialog,
        }
    }
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ExportError {
    #[error("page {page} does not exist; the file has {count} page(s)")]
    NoPage { page: usize, count: usize },
    #[error("the drawing is empty")]
    Empty,
    #[error("no cell with ID {0:?} on the page")]
    UnknownCell(String),
    #[error("scale must be a number greater than zero")]
    BadScale,
    #[error("border must be a finite number of at least zero")]
    BadBorder,
    #[error("{0}")]
    Render(#[from] diagrove_render::RenderError),
    #[error("{0}")]
    Embed(#[from] diagrove_compat_drawio::embed::EmbedError),
}

/// A PNG of page `page` (from 0) of `document`.
pub fn png(
    document: &Document,
    page: usize,
    fonts: &Fonts,
    options: &Options,
) -> Result<Vec<u8>, ExportError> {
    let job = Job::new(document, page, fonts, options)?;
    let mut png = raster::png(&job)?;
    if let Some(embed) = &options.embed {
        let xml = diagram_copy(document, page, options)?;
        png = diagrove_compat_drawio::embed::write_png_diagram(&png, &xml, embed.chunk)?;
    }
    if let Some(dpi) = options.dpi.filter(|d| d.is_finite() && *d > 0.0) {
        png = diagrove_compat_drawio::embed::write_png_dpi(&png, dpi)?;
    }
    Ok(png)
}

/// An SVG document of page `page` (from 0) of `document`, or of every page with
/// [`Options::all_pages`].
pub fn svg(
    document: &Document,
    page: usize,
    fonts: &Fonts,
    options: &Options,
) -> Result<String, ExportError> {
    let job = Job::new(document, page, fonts, options)?;
    let content = match &options.embed {
        Some(_) => Some(diagram_copy(document, page, options)?),
        None => None,
    };
    if options.all_pages {
        let mut jobs = Vec::new();
        for (i, _) in document.pages.iter().enumerate() {
            if i == page {
                jobs.push(job.clone());
                continue;
            }
            // The other pages are exported whole: a selection names cells of the
            // exported page only.
            let mut other = options.clone();
            other.selection = None;
            match Job::new(document, i, fonts, &other) {
                Ok(j) => jobs.push(j),
                // draw.io writes an empty page as a 1 x 1 picture.
                Err(ExportError::Empty) => jobs.push(Job::empty(document, i, &other)),
                Err(e) => return Err(e),
            }
        }
        Ok(svg::document_with_views(&jobs, page, content.as_deref()))
    } else {
        Ok(svg::document(&job, content.as_deref()))
    }
}

/// The drawing of one page as [`svg`] writes it between the root element's tags,
/// with what a caller needs to put a root of its own around it.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    /// The elements inside the root `svg` element of the document [`svg`] gives for
    /// the same arguments, byte for byte.
    pub body: String,
    /// The size [`svg`] gives the picture.
    pub size: (f64, f64),
    /// Where a page point lies in the body's coordinates: `p * scale + translate`.
    pub translate: (f64, f64),
    /// How many of the paint operations are label glyphs.
    pub labels: usize,
}

/// The drawing of page `page` (from 0) of `document` without the document around
/// it, for a picture that is cut differently from the export's own (the Excalidraw
/// export's pictures of single cells). A copy of the diagram and
/// [`Options::all_pages`] belong to the document and are not looked at.
pub fn svg_drawing(
    document: &Document,
    page: usize,
    fonts: &Fonts,
    options: &Options,
) -> Result<Drawing, ExportError> {
    let job = Job::new(document, page, fonts, options)?;
    let count = |element: &str| job.keeps(element);
    Ok(Drawing {
        body: svg::body_text(&job),
        size: job.frame.svg_size,
        translate: job.frame.svg_translate,
        labels: job
            .scene
            .label_items
            .iter()
            .filter(|&&i| {
                job.scene
                    .items
                    .get(i)
                    .is_some_and(|item| count(&item.element))
            })
            .count(),
    })
}

/// The scale and border an editable image was exported with, from the `scale` and
/// `border` attributes of its copy's `<mxfile>` (`getPngFileProperties`): draw.io
/// uses them when it saves the image again. Defaults 1 and 0.
pub fn file_properties(document: &Document) -> (f64, f64) {
    let attr = |name: &str| {
        document
            .passthrough
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.trim())
    };
    // parseFloat and parseInt read a leading number.
    let scale = attr("scale")
        .and_then(leading_number)
        .filter(|v| *v > 0.0)
        .unwrap_or(1.0);
    let border = attr("border")
        .and_then(leading_number)
        .map(f64::trunc)
        .filter(|v| *v > 0.0)
        .unwrap_or(0.0);
    (scale, border)
}

fn leading_number(text: &str) -> Option<f64> {
    let end = text
        .char_indices()
        .take_while(|(i, c)| {
            c.is_ascii_digit() || *c == '.' || ((*c == '-' || *c == '+') && *i == 0)
        })
        .map(|(i, c)| i + c.len_utf8())
        .last()?;
    text[..end].parse().ok().filter(|v: &f64| v.is_finite())
}

/// Everything one picture needs: the page, its display list and the frame.
#[derive(Clone)]
pub(crate) struct Job<'a> {
    pub page: &'a Page,
    pub scene: Scene,
    /// Elements painted: every element, or the selection and everything below it.
    pub painted: Option<HashSet<String>>,
    pub options: Options,
    pub shadow: bool,
    pub background: Option<diagrove_style::Color>,
    pub frame: frame::Geometry,
}

impl<'a> Job<'a> {
    fn new(
        document: &'a Document,
        index: usize,
        fonts: &Fonts,
        options: &Options,
    ) -> Result<Job<'a>, ExportError> {
        if !(options.scale.is_finite() && options.scale > 0.0) {
            return Err(ExportError::BadScale);
        }
        if !(options.border.is_finite() && options.border >= 0.0) {
            return Err(ExportError::BadBorder);
        }
        let page = document.pages.get(index).ok_or(ExportError::NoPage {
            page: index + 1,
            count: document.pages.len(),
        })?;
        let scene = diagrove_scene::build(page, fonts);
        // A selected live block takes its diagram along: the generated shapes are
        // its descendants in the expanded page the scene draws (06, "Expansion").
        let painted = match &options.selection {
            Some(ids) => Some(painted_set(
                &diagrove_mermaid::live::expand(page).page,
                ids,
            )?),
            None => None,
        };
        let shadow = options.shadow.unwrap_or(page.settings.shadow);
        let frame = frame::Geometry::new(&scene, page, options, painted.as_ref(), shadow)?;
        Ok(Job {
            page,
            scene,
            painted,
            options: options.clone(),
            shadow,
            background: background(page, options),
            frame,
        })
    }

    /// A page with nothing to draw, as a 1 x 1 picture.
    fn empty(document: &'a Document, index: usize, options: &Options) -> Job<'a> {
        let page = &document.pages[index];
        let shadow = options.shadow.unwrap_or(page.settings.shadow);
        Job {
            page,
            scene: Scene::default(),
            painted: None,
            options: options.clone(),
            shadow,
            background: background(page, options),
            frame: frame::Geometry::unit(options),
        }
    }

    pub(crate) fn keeps(&self, element: &str) -> bool {
        self.painted
            .as_ref()
            .is_none_or(|set| set.contains(element))
    }
}

/// The background colour: none when transparent; the page's colour; white when the
/// page has none (`Editor.pageBackgroundColor`, light theme).
fn background(page: &Page, options: &Options) -> Option<diagrove_style::Color> {
    if options.transparent {
        return None;
    }
    match page.settings.background.as_deref().map(str::trim) {
        None | Some("") | Some("none") => Some(diagrove_style::Color::WHITE),
        Some(value) => {
            Some(diagrove_style::Color::parse(value).unwrap_or(diagrove_style::Color::WHITE))
        }
    }
}

/// The selected cells and everything below them. Unknown IDs are an error; the
/// root and layers are not cells and are refused as unknown.
fn painted_set(page: &Page, ids: &[String]) -> Result<HashSet<String>, ExportError> {
    let mut set = HashSet::new();
    for id in ids {
        let known = page
            .get(id)
            .is_some_and(|e| e.kind != diagrove_model::ElementKind::Structural);
        if !known {
            return Err(ExportError::UnknownCell(id.clone()));
        }
        set.insert(id.clone());
    }
    // Everything whose ancestor chain meets the selection.
    for element in page.elements() {
        if set.contains(&element.id) {
            continue;
        }
        if page.ancestors(&element.id).any(|a| set.contains(&a.id)) {
            set.insert(element.id.clone());
        }
    }
    Ok(set)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_properties_read_like_draw_io() {
        let mut doc = Document::default();
        assert_eq!(file_properties(&doc), (1.0, 0.0));
        doc.passthrough = vec![
            ("scale".into(), "1.5".into()),
            ("border".into(), "10.7px".into()),
        ];
        assert_eq!(file_properties(&doc), (1.5, 10.0));
        doc.passthrough = vec![("scale".into(), "-2".into()), ("border".into(), "x".into())];
        assert_eq!(file_properties(&doc), (1.0, 0.0));
    }
}
