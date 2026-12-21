//! WebAssembly bindings for the read-only browser viewer (`web/`).
//!
//! A thin layer over the same pipeline the CLI uses: `.drawio` text in, pages listed,
//! one page out as PNG bytes or an SVG string, plus the notes on what was not rendered
//! faithfully. [`Viewer`] holds the logic as plain Rust so it is tested natively;
//! [`Diagram`] is the JavaScript-facing wrapper.
//!
//! This is a stopgap viewer, not the editor canvas of docs/specs/10-ui.md: nothing
//! here draws UI, pans or edits.

use std::cell::OnceCell;

use diagrove_compat_drawio::Import;
use diagrove_render::{PngOptions, RenderError};
use diagrove_scene::Scene;
use diagrove_text::Fonts;
use wasm_bindgen::prelude::*;

/// A parsed file and the scenes built from it so far.
pub struct Viewer {
    import: Import,
    fonts: Fonts,
    /// One slot per page, filled on first use: zooming re-renders the same scene.
    scenes: Vec<OnceCell<Scene>>,
}

/// One thing a page contains that was not rendered faithfully.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageNote {
    /// Id of the cell the note is about.
    pub element: String,
    pub message: String,
}

impl Viewer {
    /// Parses `.drawio` text. Fails on malformed input and on files without pages.
    pub fn parse(text: &str) -> Result<Self, String> {
        let import = diagrove_compat_drawio::import_str(text).map_err(|e| e.to_string())?;
        if import.document.pages.is_empty() {
            return Err("the file contains no pages".to_owned());
        }
        let scenes = import
            .document
            .pages
            .iter()
            .map(|_| OnceCell::new())
            .collect();
        Ok(Self {
            import,
            fonts: Fonts::bundled(),
            scenes,
        })
    }

    pub fn page_count(&self) -> usize {
        self.import.document.pages.len()
    }

    /// Page names in file order; the position in the list is the page index.
    pub fn page_names(&self) -> Vec<String> {
        self.import
            .document
            .pages
            .iter()
            .map(|p| p.name.clone())
            .collect()
    }

    /// Non-fatal import warnings, each prefixed with its page number.
    pub fn warnings(&self) -> Vec<String> {
        self.import
            .warnings
            .iter()
            .map(|w| format!("page {}: {}", w.page + 1, w.message))
            .collect()
    }

    fn scene(&self, page: usize) -> Result<&Scene, String> {
        let count = self.page_count();
        let slot = self.scenes.get(page).ok_or_else(|| {
            format!(
                "page {} does not exist; the file has {count} page(s)",
                page.saturating_add(1)
            )
        })?;
        Ok(slot
            .get_or_init(|| diagrove_scene::build(&self.import.document.pages[page], &self.fonts)))
    }

    /// Width and height of the page's content in diagram units (CSS pixels at scale 1).
    /// Both are zero for a page with no visible content.
    pub fn page_size(&self, page: usize) -> Result<(f64, f64), String> {
        let bounds = self.scene(page)?.bounds;
        Ok((bounds.width.max(0.0), bounds.height.max(0.0)))
    }

    /// The page's background colour as written in the file, if it has one.
    pub fn page_background(&self, page: usize) -> Option<String> {
        let page = self.import.document.pages.get(page)?;
        page.settings.background.clone()
    }

    /// PNG bytes for a page (zero-based index). `background` is a colour such as
    /// `#ffffff`; `None` leaves the image transparent.
    pub fn render_png(
        &self,
        page: usize,
        scale: f64,
        background: Option<&str>,
    ) -> Result<Vec<u8>, String> {
        let background = background
            .map(|value| {
                diagrove_style::Color::parse(value)
                    .map(|c| [c.r, c.g, c.b, c.a])
                    .ok_or_else(|| format!("{value:?} is not a colour; use the form #RRGGBB"))
            })
            .transpose()?;
        diagrove_render::to_png(self.scene(page)?, PngOptions { scale, background })
            .map_err(|e| e.to_string())
    }

    /// A standalone SVG document for a page (zero-based index).
    pub fn render_svg(&self, page: usize) -> Result<String, String> {
        let scene = self.scene(page)?;
        // An empty page is an error here too, so both formats report it the same way.
        // The raster size limit does not apply to SVG.
        match diagrove_render::pixel_size(scene, 1.0) {
            Ok(_) | Err(RenderError::TooLarge { .. }) => Ok(diagrove_render::to_svg(scene)),
            Err(other) => Err(other.to_string()),
        }
    }

    /// What `diagrove info` lists for the page, in the order the scene produced it.
    pub fn notes(&self, page: usize) -> Result<Vec<PageNote>, String> {
        Ok(self
            .scene(page)?
            .notes
            .iter()
            .map(|n| PageNote {
                element: n.element.clone(),
                message: n.message.clone(),
            })
            .collect())
    }
}

fn js_error(message: String) -> JsError {
    JsError::new(&message)
}

/// A note about one cell, as seen from JavaScript.
#[wasm_bindgen]
pub struct Note {
    element: String,
    message: String,
}

#[wasm_bindgen]
impl Note {
    /// Id of the cell the note is about.
    #[wasm_bindgen(getter)]
    pub fn element(&self) -> String {
        self.element.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn message(&self) -> String {
        self.message.clone()
    }
}

/// A parsed `.drawio` file. Page indices are zero-based throughout.
#[wasm_bindgen]
pub struct Diagram {
    viewer: Viewer,
}

#[wasm_bindgen]
impl Diagram {
    /// Parses `.drawio` text; throws an `Error` with a readable message on bad input.
    #[wasm_bindgen(constructor)]
    pub fn new(text: &str) -> Result<Diagram, JsError> {
        Viewer::parse(text)
            .map(|viewer| Diagram { viewer })
            .map_err(js_error)
    }

    #[wasm_bindgen(getter, js_name = pageCount)]
    pub fn page_count(&self) -> usize {
        self.viewer.page_count()
    }

    /// Page names in file order; the array position is the page index.
    #[wasm_bindgen(js_name = pageNames)]
    pub fn page_names(&self) -> Vec<String> {
        self.viewer.page_names()
    }

    /// Non-fatal import warnings.
    pub fn warnings(&self) -> Vec<String> {
        self.viewer.warnings()
    }

    /// `[width, height]` of the page's content in CSS pixels at scale 1.
    #[wasm_bindgen(js_name = pageSize)]
    pub fn page_size(&self, page: usize) -> Result<Vec<f64>, JsError> {
        let (width, height) = self.viewer.page_size(page).map_err(js_error)?;
        Ok(vec![width, height])
    }

    /// The page's background colour as written in the file, if any.
    #[wasm_bindgen(js_name = pageBackground)]
    pub fn page_background(&self, page: usize) -> Option<String> {
        self.viewer.page_background(page)
    }

    /// PNG bytes for a page. `background` is a colour such as `#ffffff`; omit it for
    /// a transparent image.
    #[wasm_bindgen(js_name = renderPng)]
    pub fn render_png(
        &self,
        page: usize,
        scale: f64,
        background: Option<String>,
    ) -> Result<Vec<u8>, JsError> {
        self.viewer
            .render_png(page, scale, background.as_deref())
            .map_err(js_error)
    }

    /// A standalone SVG document for a page.
    #[wasm_bindgen(js_name = renderSvg)]
    pub fn render_svg(&self, page: usize) -> Result<String, JsError> {
        self.viewer.render_svg(page).map_err(js_error)
    }

    /// What was not rendered faithfully on a page, as `diagrove info` lists it.
    pub fn notes(&self, page: usize) -> Result<Vec<Note>, JsError> {
        Ok(self
            .viewer
            .notes(page)
            .map_err(js_error)?
            .into_iter()
            .map(|n| Note {
                element: n.element,
                message: n.message,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLOWCHART: &str = include_str!("../../../corpus/unit/structure-flowchart.drawio");
    const TWO_PAGES: &str = include_str!("../../../web/samples/two-pages.drawio");

    #[test]
    fn matches_the_cli_pipeline() {
        let viewer = Viewer::parse(FLOWCHART).unwrap();
        assert_eq!(viewer.page_names(), ["Page-1"]);

        let import = diagrove_compat_drawio::import_str(FLOWCHART).unwrap();
        let scene = diagrove_scene::build(&import.document.pages[0], &Fonts::bundled());
        let png = diagrove_render::to_png(&scene, PngOptions::default()).unwrap();
        assert_eq!(viewer.render_png(0, 1.0, None).unwrap(), png);
        assert_eq!(
            viewer.render_svg(0).unwrap(),
            diagrove_render::to_svg(&scene)
        );
        assert_eq!(viewer.notes(0).unwrap().len(), scene.notes.len());
    }

    #[test]
    fn lists_and_renders_every_page() {
        let viewer = Viewer::parse(TWO_PAGES).unwrap();
        assert_eq!(viewer.page_names(), ["Overview", "Detail"]);
        let first = viewer.render_png(0, 1.0, None).unwrap();
        let second = viewer.render_png(1, 1.0, None).unwrap();
        assert!(first.starts_with(b"\x89PNG"));
        assert_ne!(first, second);
        assert!(viewer.render_svg(1).unwrap().starts_with("<svg"));
    }

    #[test]
    fn scale_changes_the_pixel_size() {
        let viewer = Viewer::parse(FLOWCHART).unwrap();
        let one = viewer.render_png(0, 1.0, None).unwrap();
        let two = viewer.render_png(0, 2.0, Some("#ffffff")).unwrap();
        let width = |png: &[u8]| u32::from_be_bytes(png[16..20].try_into().unwrap());
        assert_eq!(width(&two), width(&one) * 2);
    }

    #[test]
    fn errors_are_readable() {
        let bad = Viewer::parse("<mxfile><diagram").err().unwrap();
        assert!(bad.starts_with("XML error"), "{bad}");

        let none = Viewer::parse("<mxfile/>").err().unwrap();
        assert_eq!(none, "the file contains no pages");

        let empty = Viewer::parse(
            "<mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/></root></mxGraphModel>",
        )
        .unwrap();
        assert_eq!(empty.page_size(0).unwrap(), (0.0, 0.0));
        let message = empty.render_png(0, 1.0, None).err().unwrap();
        assert!(message.contains("no visible content"), "{message}");
        assert_eq!(empty.render_svg(0).err().unwrap(), message);

        let viewer = Viewer::parse(FLOWCHART).unwrap();
        let missing = viewer.render_png(3, 1.0, None).err().unwrap();
        assert!(missing.contains("page 4"), "{missing}");
        assert!(viewer.render_png(0, 0.0, None).is_err());
        assert!(viewer.render_png(0, 1.0, Some("nope")).is_err());
    }
}
