//! Bundled fonts, family resolution, shaping and glyph outlines.
//!
//! The bundled set is Liberation Sans, Serif and Mono in four styles each, plus the
//! families an Excalidraw scene names (docs/specs/07-excalidraw.md, "Text"). Family
//! names resolve the way the reference environment's Chromium resolves them, which
//! was measured there and is recorded in docs/specs/05-rendering-and-text.md; the
//! Excalidraw families, which that environment does not have, resolve to themselves.

use std::sync::OnceLock;

use diagrove_geom::{Path, Point};
use harfrust::{Buffer, ShapeOptions, ShaperFont};
use skrifa::font::glyph::outline::{DrawMemory, DrawOptions, PathContourStart, PathSink};
use skrifa::font::metrics::{LineExtents, Metrics};
use skrifa::font::Font;
use skrifa::{GlyphId, HintOptions, RasterTarget, ScalerFont};

macro_rules! font_data {
    ($name:literal) => {
        include_bytes!(concat!("../../../assets/fonts/liberation/", $name, ".ttf"))
    };
}

/// The Liberation faces in the order family * 4 + bold + 2 * italic. These are
/// loaded with the font set; every other face is loaded when text first uses it.
const FACE_DATA: [&[u8]; LIBERATION_FACES] = [
    font_data!("LiberationSans-Regular"),
    font_data!("LiberationSans-Bold"),
    font_data!("LiberationSans-Italic"),
    font_data!("LiberationSans-BoldItalic"),
    font_data!("LiberationSerif-Regular"),
    font_data!("LiberationSerif-Bold"),
    font_data!("LiberationSerif-Italic"),
    font_data!("LiberationSerif-BoldItalic"),
    font_data!("LiberationMono-Regular"),
    font_data!("LiberationMono-Bold"),
    font_data!("LiberationMono-Italic"),
    font_data!("LiberationMono-BoldItalic"),
];

const LIBERATION_FACES: usize = 12;

macro_rules! asset {
    ($path:literal) => {
        include_bytes!(concat!("../../../assets/fonts/", $path))
    };
}

/// The bytes of a face as they are shipped.
#[derive(Clone, Copy)]
enum Shipped {
    /// A TrueType file, read in place.
    Sfnt(&'static [u8]),
    /// A WOFF2 file, kept exactly as its upstream publishes it and decompressed
    /// once per process.
    Woff2(&'static [u8]),
}

/// A face outside the Liberation set.
struct Extra {
    data: Shipped,
    /// The weight to instantiate a variable font at.
    weight: Option<f32>,
}

const fn extra(data: Shipped) -> Extra {
    Extra { data, weight: None }
}

// Face indices of the families below, from `LIBERATION_FACES` on.
const EXCALIFONT: usize = LIBERATION_FACES;
const VIRGIL: usize = EXCALIFONT + 1;
const CASCADIA: usize = VIRGIL + 1;
const NUNITO: usize = CASCADIA + 1;
const NUNITO_BOLD: usize = NUNITO + 1;
const LILITA_ONE: usize = NUNITO_BOLD + 1;
const COMIC_SHANNS: usize = LILITA_ONE + 1;
const ASSISTANT: usize = COMIC_SHANNS + 1;
const ASSISTANT_BOLD: usize = ASSISTANT + 1;
const EXTRA_FACES: usize = ASSISTANT_BOLD + 1 - LIBERATION_FACES;

/// The faces of the Excalidraw families, in the order of the indices above. A
/// family has the faces listed here and no others: a bold or italic request it
/// cannot meet is drawn with the nearest face it has, with nothing synthesised.
const EXTRA_DATA: [Extra; EXTRA_FACES] = [
    extra(Shipped::Woff2(asset!(
        "excalifont/Excalifont-Regular.woff2"
    ))),
    extra(Shipped::Woff2(asset!("virgil/Virgil-Regular.woff2"))),
    extra(Shipped::Sfnt(asset!(
        "cascadia-code/CascadiaCode-Regular.ttf"
    ))),
    // One variable file holds every weight of Nunito; its default is ExtraLight.
    Extra {
        data: Shipped::Sfnt(asset!("nunito/Nunito[wght].ttf")),
        weight: Some(400.0),
    },
    Extra {
        data: Shipped::Sfnt(asset!("nunito/Nunito[wght].ttf")),
        weight: Some(700.0),
    },
    extra(Shipped::Sfnt(asset!("lilita-one/LilitaOne-Regular.ttf"))),
    extra(Shipped::Sfnt(asset!(
        "comic-shanns/ComicShanns-Regular.ttf"
    ))),
    extra(Shipped::Sfnt(asset!("assistant/Assistant-Regular.ttf"))),
    extra(Shipped::Sfnt(asset!("assistant/Assistant-Bold.ttf"))),
];

/// Decompressed WOFF2 faces, shared by every font set of the process.
static DECODED: [OnceLock<Vec<u8>>; EXTRA_FACES] = [const { OnceLock::new() }; EXTRA_FACES];

/// The TrueType bytes of face `index`, decompressing them on first use.
fn face_data(index: usize) -> &'static [u8] {
    let Some(at) = index.checked_sub(LIBERATION_FACES) else {
        return FACE_DATA[index];
    };
    match EXTRA_DATA[at].data {
        Shipped::Sfnt(data) => data,
        Shipped::Woff2(data) => DECODED[at]
            .get_or_init(|| wuff::decompress_woff2(data).expect("bundled font decompresses")),
    }
}

/// A bundled font family.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    /// Liberation Sans.
    Sans,
    /// Liberation Serif.
    Serif,
    /// Liberation Mono.
    Mono,
    Excalifont,
    Virgil,
    /// Cascadia Code.
    Cascadia,
    Nunito,
    LilitaOne,
    ComicShanns,
    Assistant,
}

/// Vertical metrics of a font the reference environment uses but that is not
/// bundled. Layout takes its line metrics from here while glyphs come from the
/// bundled stand-in, so the label box matches even though the glyph shapes do not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stand {
    /// Tlwg Typo, the reference's generic `monospace`.
    TlwgTypo,
    /// Loma, the reference's `system-ui`.
    Loma,
}

/// How a CSS family list resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FamilyMatch {
    pub family: Family,
    pub(crate) stand: Option<Stand>,
    /// Set when the result is not what the reference draws, or is a fallback the
    /// reference also takes; the text is ready to use as a note.
    pub note: Option<String>,
    faithful: bool,
}

impl FamilyMatch {
    /// Whether the bundled family is the one the reference environment draws.
    pub fn is_faithful(&self) -> bool {
        self.faithful
    }
}

/// Resolves a CSS `font-family` list the way the reference environment does.
///
/// Measured there: Helvetica and Arial are Liberation Sans, Times and Times New Roman
/// are Liberation Serif, Courier and Courier New are Liberation Mono; `sans-serif` and
/// `serif` are the matching Liberation families; `monospace` is Tlwg Typo and
/// `system-ui` is Loma, neither bundled; any other name is skipped, and a list with no
/// usable name falls back to Liberation Serif.
///
/// The Excalidraw families (Excalifont, Virgil, Cascadia or Cascadia Code, Nunito,
/// Lilita One, Comic Shanns, Assistant) are not installed there. They resolve to
/// their own bundled fonts, as they do in a browser that has them.
pub fn resolve_family(list: &str) -> FamilyMatch {
    let exact = |family| FamilyMatch {
        family,
        stand: None,
        note: None,
        faithful: true,
    };
    let mut first_unknown: Option<String> = None;
    for raw in list.split(',') {
        let name = raw.trim().trim_matches(['"', '\'']).trim();
        let lower = name.to_ascii_lowercase();
        match lower.as_str() {
            "helvetica" | "arial" | "liberation sans" | "sans-serif" => return exact(Family::Sans),
            "times new roman" | "times" | "liberation serif" | "serif" => {
                return exact(Family::Serif)
            }
            "courier new" | "courier" | "liberation mono" => return exact(Family::Mono),
            "excalifont" => return exact(Family::Excalifont),
            "virgil" => return exact(Family::Virgil),
            "cascadia" | "cascadia code" => return exact(Family::Cascadia),
            "nunito" => return exact(Family::Nunito),
            "lilita one" => return exact(Family::LilitaOne),
            "comic shanns" => return exact(Family::ComicShanns),
            "assistant" => return exact(Family::Assistant),
            "monospace" => {
                return FamilyMatch {
                    family: Family::Mono,
                    stand: Some(Stand::TlwgTypo),
                    note: Some(
                        "generic monospace is Tlwg Typo in the reference environment, which is \
                         not bundled; drawn with Liberation Mono"
                            .to_owned(),
                    ),
                    faithful: false,
                }
            }
            "system-ui" => {
                return FamilyMatch {
                    family: Family::Sans,
                    stand: Some(Stand::Loma),
                    note: Some(
                        "system-ui is Loma in the reference environment, which is not bundled; \
                         drawn with Liberation Sans"
                            .to_owned(),
                    ),
                    faithful: false,
                }
            }
            "" => {}
            _ => {
                if let Some(family) = unbundled_reference_font(&lower) {
                    return FamilyMatch {
                        family,
                        stand: None,
                        note: Some(format!(
                            "font {name:?} is installed in the reference environment but not \
                             bundled; drawn with a Liberation family"
                        )),
                        faithful: false,
                    };
                }
                if first_unknown.is_none() {
                    first_unknown = Some(name.to_owned());
                }
            }
        }
    }
    FamilyMatch {
        family: Family::Serif,
        stand: None,
        note: first_unknown.map(|name| {
            format!(
                "font {name:?} is not available; drawn with Liberation Serif, the fallback \
                 the reference environment also uses"
            )
        }),
        faithful: false,
    }
}

/// Fonts the reference container has installed besides the Liberation set.
fn unbundled_reference_font(lower: &str) -> Option<Family> {
    Some(match lower {
        "freesans"
        | "loma"
        | "garuda"
        | "umpush"
        | "waree"
        | "laksaman"
        | "sawasdee"
        | "purisa"
        | "wenquanyi zen hei"
        | "wenquanyi zen hei sharp" => Family::Sans,
        "freeserif" | "kinnari" | "norasi" => Family::Serif,
        "freemono"
        | "tlwg typo"
        | "tlwg mono"
        | "tlwg typist"
        | "tlwg typewriter"
        | "wenquanyi zen hei mono" => Family::Mono,
        _ => return None,
    })
}

pub struct Fonts {
    /// The Liberation faces.
    faces: Vec<Face>,
    /// The other faces, each loaded when text first uses it.
    extra: [OnceLock<Face>; EXTRA_FACES],
}

/// One bundled font with the metrics that layout needs, in font units.
pub(crate) struct Face {
    pub font: Font,
    pub units_per_em: f64,
    /// Ascent above and descent below the baseline, both positive.
    pub ascent: f64,
    pub descent: f64,
    pub line_gap: f64,
    pub x_height: f64,
    /// Distance of the underline's centre below the baseline, and its thickness.
    pub underline_offset: f64,
    pub underline_thickness: f64,
}

impl Face {
    fn load(data: &'static [u8], weight: Option<f32>) -> Self {
        let font = Font::new(data, 0).expect("bundled font parses");
        let font = match weight {
            Some(weight) => font
                .instance_builder()
                .variations([("wght", weight)])
                .build(),
            None => font,
        };
        let metrics = *font.metrics();
        let (ascent, descent) = line_extents(&metrics);
        let units_per_em = f64::from(metrics.units_per_em);
        let style = font.style_metrics();
        let (underline_offset, underline_thickness) = style
            .underline
            .map_or((units_per_em * 0.1, units_per_em * 0.05), |u| {
                (-u.position.to_f64(), u.thickness.to_f64())
            });
        Self {
            units_per_em,
            ascent,
            descent,
            line_gap: metrics.h_line().map_or(0.0, |line| line.line_gap.to_f64()),
            x_height: metrics
                .x_height
                .map_or(units_per_em * 0.5, |value| value.to_f64()),
            underline_offset,
            underline_thickness,
            font,
        }
    }
}

/// Ascent and descent in font units, both positive: the `OS/2` typographic values
/// when the font asks for them, otherwise `hhea`, falling back to `OS/2` (typographic,
/// then Windows) where `hhea` leaves a value at zero.
fn line_extents(metrics: &Metrics) -> (f64, f64) {
    let typo = metrics.typo_line.map(|line| line.extents());
    if let (true, Some(line)) = (metrics.use_typo_metrics, typo) {
        return (line.ascender.to_f64(), -line.descender.to_f64());
    }
    let hhea = metrics.hhea_line.map(|line| line.extents());
    let pick = |select: fn(&LineExtents<_>) -> f64| {
        [hhea, typo, metrics.win_line]
            .iter()
            .flatten()
            .map(select)
            .find(|value| *value != 0.0)
            .unwrap_or(0.0)
    };
    (
        pick(|line| line.ascender.to_f64()),
        pick(|line| -line.descender.to_f64()),
    )
}

impl Default for Fonts {
    fn default() -> Self {
        Self::bundled()
    }
}

/// A face at a size, with the family stand-in that supplies its line metrics.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FontRef {
    pub face: usize,
    pub size: f64,
    pub stand: Option<Stand>,
}

/// Line metrics of a font at a size, the way Chromium derives them: ascent and
/// descent are each rounded to whole pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ScaledMetrics {
    pub ascent: f64,
    pub descent: f64,
    /// Line gap, rounded, for `line-height: normal`.
    pub line_gap: f64,
    pub x_height: f64,
    pub underline_offset: f64,
    pub underline_thickness: f64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ShapedGlyph {
    pub id: u16,
    /// Byte offset in the shaped text of the cluster this glyph belongs to.
    pub cluster: usize,
    pub advance: f64,
    pub x_offset: f64,
    pub y_offset: f64,
}

/// The TrueType bytes of a bundled face, so that the editor shell can set its own
/// text in the same fonts without embedding them twice. A variable font comes as
/// the whole file, at its default location.
pub fn bundled_face_data(family: Family, bold: bool, italic: bool) -> &'static [u8] {
    face_data(Fonts::face_of(family, bold, italic))
}

impl Fonts {
    /// The bundled font set. Panics only if the embedded font data is corrupt.
    pub fn bundled() -> Self {
        Self {
            faces: FACE_DATA
                .iter()
                .map(|data| Face::load(data, None))
                .collect(),
            extra: [const { OnceLock::new() }; EXTRA_FACES],
        }
    }

    /// The face at `index`, loading it if this is its first use.
    pub(crate) fn face(&self, index: usize) -> &Face {
        match index.checked_sub(LIBERATION_FACES) {
            None => &self.faces[index],
            Some(at) => {
                self.extra[at].get_or_init(|| Face::load(face_data(index), EXTRA_DATA[at].weight))
            }
        }
    }

    /// The face that draws `family` in a style. A family without the bold or
    /// italic face asked for gives the nearest face it has.
    pub(crate) fn face_of(family: Family, bold: bool, italic: bool) -> usize {
        let liberation = |base: usize| base + usize::from(bold) + 2 * usize::from(italic);
        match family {
            Family::Sans => liberation(0),
            Family::Serif => liberation(4),
            Family::Mono => liberation(8),
            Family::Excalifont => EXCALIFONT,
            Family::Virgil => VIRGIL,
            Family::Cascadia => CASCADIA,
            Family::Nunito if bold => NUNITO_BOLD,
            Family::Nunito => NUNITO,
            Family::LilitaOne => LILITA_ONE,
            Family::ComicShanns => COMIC_SHANNS,
            Family::Assistant if bold => ASSISTANT_BOLD,
            Family::Assistant => ASSISTANT,
        }
    }

    pub(crate) fn metrics(&self, font: FontRef) -> ScaledMetrics {
        let face = self.face(font.face);
        let scale = font.size / face.units_per_em;
        // (ascent, descent, x-height, underline offset, underline thickness) per em.
        let stand = match font.stand {
            Some(Stand::TlwgTypo) => Some((0.882, 0.364, 0.417, 0.075, 0.05)),
            Some(Stand::Loma) => Some((
                2353.0 / 2048.0,
                902.0 / 2048.0,
                1062.0 / 2048.0,
                160.0 / 2048.0,
                20.0 / 2048.0,
            )),
            None => None,
        };
        match stand {
            Some((ascent, descent, x_height, offset, thickness)) => ScaledMetrics {
                ascent: (ascent * font.size).round(),
                descent: (descent * font.size).round(),
                line_gap: 0.0,
                x_height: x_height * font.size,
                underline_offset: offset * font.size,
                underline_thickness: thickness * font.size,
            },
            None => ScaledMetrics {
                ascent: (face.ascent * scale).round(),
                descent: (face.descent * scale).round(),
                line_gap: (face.line_gap * scale).round(),
                x_height: face.x_height * scale,
                underline_offset: face.underline_offset * scale,
                underline_thickness: face.underline_thickness * scale,
            },
        }
    }

    /// Shapes `text` as one run. Advances and offsets are in pixels at `font.size`.
    pub(crate) fn shape(&self, font: FontRef, text: &str) -> Vec<ShapedGlyph> {
        let face = self.face(font.face);
        let scale = font.size / face.units_per_em;
        let shaper = ShaperFont::new(&face.font);
        let mut buffer = Buffer::new();
        buffer.push_str(text);
        buffer.guess_segment_properties();
        if harfrust::shape(&shaper, &mut buffer, ShapeOptions::new()).is_err() {
            return Vec::new();
        }
        buffer
            .glyph_infos()
            .iter()
            .zip(buffer.glyph_positions())
            .map(|(info, pos)| ShapedGlyph {
                id: info.glyph_id as u16,
                cluster: info.cluster as usize,
                advance: f64::from(pos.x_advance) * scale,
                x_offset: f64::from(pos.x_offset) * scale,
                y_offset: f64::from(pos.y_offset) * scale,
            })
            .collect()
    }

    /// A scaler that draws glyphs of `font` fitted to the pixel grid the way the
    /// reference Chromium does on Linux: FreeType's light automatic hinting, which
    /// moves points vertically only and leaves advances alone.
    pub(crate) fn hinted_scaler(&self, font: FontRef) -> ScalerFont {
        ScalerFont::hinted(
            self.face(font.face).font.clone(),
            font.size as f32,
            HintOptions::auto().with_target(RasterTarget::Light),
        )
    }

    /// Appends the hinted outline of glyph `id` with its origin at `origin`.
    pub(crate) fn append_hinted_glyph(
        scaler: &ScalerFont,
        path: &mut Path,
        id: u16,
        origin: Point,
    ) {
        let mut sink = Sink {
            path,
            scale: 1.0,
            origin,
            start: (0.0, 0.0),
            last: (0.0, 0.0),
            curved: false,
        };
        if let Some(outline) = scaler.outline(GlyphId::new(u32::from(id))) {
            let _ = outline.draw(DrawMemory::Scratch, &mut sink);
        }
    }

    /// Appends the unhinted outline of glyph `id` with its origin at `origin`.
    pub(crate) fn append_glyph(&self, path: &mut Path, font: FontRef, id: u16, origin: Point) {
        let face = self.face(font.face);
        let outlines = face.font.outline_glyphs();
        let options = DrawOptions::new().with_contour_start(PathContourStart::ScanForward);
        let mut sink = Sink {
            path,
            scale: font.size / face.units_per_em,
            origin,
            start: (0.0, 0.0),
            last: (0.0, 0.0),
            curved: false,
        };
        if let Some(outline) = outlines.get(GlyphId::new(u32::from(id))) {
            let _ = outline.draw(&options, DrawMemory::Scratch, &mut sink);
        }
    }
}

pub(crate) struct Sink<'a> {
    pub path: &'a mut Path,
    pub scale: f64,
    pub origin: Point,
    /// First and latest point of the open contour, in font units.
    pub start: (f32, f32),
    pub last: (f32, f32),
    /// Whether the latest segment of the open contour is a curve.
    pub curved: bool,
}

impl Sink<'_> {
    fn map(&self, x: f32, y: f32) -> Point {
        Point::new(
            self.origin.x + f64::from(x) * self.scale,
            self.origin.y - f64::from(y) * self.scale,
        )
    }
}

impl PathSink for Sink<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.map(x, y);
        self.path.move_to(p.x, p.y);
        self.start = (x, y);
        self.last = (x, y);
        self.curved = false;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.map(x, y);
        self.path.line_to(p.x, p.y);
        self.last = (x, y);
        self.curved = false;
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let c = self.map(x1, y1);
        let p = self.map(x, y);
        self.path.quad_to(c.x, c.y, p.x, p.y);
        self.last = (x, y);
        self.curved = true;
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (c1, c2, p) = (self.map(x1, y1), self.map(x2, y2), self.map(x, y));
        self.path.cubic_to(c1, c2, p);
        self.last = (x, y);
        self.curved = true;
    }

    fn close(&mut self) {
        // The closing edge of a contour arrives implicit unless a curve ends it.
        // Emitting it keeps the path, and with it the SVG output, the same as it was
        // with the previous font parser.
        if !(self.curved && self.last == self.start) {
            let (x, y) = self.start;
            self.line_to(x, y);
        }
        self.path.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One face of an Excalidraw family: the names that select it, whether the
    /// request is bold, and what the font file says, read with fontTools: units
    /// per em, the advances of `H` and `x`, ascent and descent.
    struct Case {
        names: &'static [&'static str],
        family: Family,
        bold: bool,
        units: f64,
        cap_h: f64,
        x: f64,
        ascent: f64,
        descent: f64,
    }

    const fn case(
        names: &'static [&'static str],
        family: Family,
        bold: bool,
        numbers: [f64; 5],
    ) -> Case {
        let [units, cap_h, x, ascent, descent] = numbers;
        Case {
            names,
            family,
            bold,
            units,
            cap_h,
            x,
            ascent,
            descent,
        }
    }

    const CASES: [Case; 9] = [
        case(
            &["Excalifont"],
            Family::Excalifont,
            false,
            [1000.0, 573.0, 591.0, 886.0, 374.0],
        ),
        case(
            &["Virgil"],
            Family::Virgil,
            false,
            [1000.0, 551.0, 562.0, 886.0, 374.0],
        ),
        case(
            &["Cascadia", "Cascadia Code"],
            Family::Cascadia,
            false,
            [2048.0, 1200.0, 1200.0, 1900.0, 480.0],
        ),
        // Nunito's file is variable and defaults to ExtraLight; these are the
        // advances of its instances at weights 400 and 700.
        case(
            &["Nunito"],
            Family::Nunito,
            false,
            [1000.0, 761.0, 525.0, 1011.0, 353.0],
        ),
        case(
            &["Nunito"],
            Family::Nunito,
            true,
            [1000.0, 773.0, 546.0, 1011.0, 353.0],
        ),
        case(
            &["Lilita One"],
            Family::LilitaOne,
            false,
            [1000.0, 644.0, 557.0, 923.0, 220.0],
        ),
        case(
            &["Comic Shanns"],
            Family::ComicShanns,
            false,
            [1000.0, 550.0, 550.0, 750.0, 250.0],
        ),
        case(
            &["Assistant"],
            Family::Assistant,
            false,
            [1000.0, 648.0, 436.0, 1021.0, 287.0],
        ),
        case(
            &["Assistant"],
            Family::Assistant,
            true,
            [1000.0, 670.0, 503.0, 1021.0, 287.0],
        ),
    ];

    fn advance(fonts: &Fonts, font: FontRef, text: &str) -> f64 {
        fonts.shape(font, text).iter().map(|g| g.advance).sum()
    }

    #[test]
    fn excalidraw_family_names_resolve_to_their_own_family() {
        for case in &CASES {
            for name in case.names {
                let spellings = [
                    (*name).to_owned(),
                    name.to_ascii_lowercase(),
                    name.to_ascii_uppercase(),
                    format!("\"{name}\", sans-serif"),
                    format!("No Such Font, '{name}'"),
                ];
                for list in &spellings {
                    let m = resolve_family(list);
                    assert_eq!(m.family, case.family, "{list}");
                    assert!(m.is_faithful(), "{list}");
                    assert_eq!(m.note, None, "{list}");
                    assert_eq!(m.stand, None, "{list}");
                }
            }
        }
    }

    #[test]
    fn excalidraw_families_measure_with_their_own_fonts() {
        let fonts = Fonts::bundled();
        let fallback = Fonts::face_of(Family::Serif, false, false);
        for case in &CASES {
            let face = Fonts::face_of(case.family, case.bold, false);
            assert!(face >= LIBERATION_FACES, "{:?}", case.family);
            // At a size of one em in font units, pixels are font units.
            let font = FontRef {
                face,
                size: case.units,
                stand: None,
            };
            let what = format!("{:?} bold {}", case.family, case.bold);
            assert_eq!(advance(&fonts, font, "H"), case.cap_h, "{what}");
            assert_eq!(advance(&fonts, font, "x"), case.x, "{what}");
            let metrics = fonts.metrics(font);
            assert_eq!(metrics.ascent, case.ascent, "{what}");
            assert_eq!(metrics.descent, case.descent, "{what}");

            // Not the metrics of the fallback the name used to get.
            let serif = FontRef {
                face: fallback,
                size: 16.0,
                stand: None,
            };
            let own = FontRef { size: 16.0, ..font };
            assert_ne!(
                advance(&fonts, own, "Hxg"),
                advance(&fonts, serif, "Hxg"),
                "{what}"
            );
            // Every face has outlines for plain text.
            let mut path = Path::new();
            let glyph = fonts.shape(own, "g")[0].id;
            fonts.append_glyph(&mut path, own, glyph, Point::new(0.0, 0.0));
            assert!(path.bounds().is_some(), "{what}");
        }
    }

    #[test]
    fn a_missing_bold_or_italic_face_gives_the_nearest_face() {
        for family in [
            Family::Excalifont,
            Family::Virgil,
            Family::Cascadia,
            Family::LilitaOne,
            Family::ComicShanns,
        ] {
            let regular = Fonts::face_of(family, false, false);
            for (bold, italic) in [(true, false), (false, true), (true, true)] {
                assert_eq!(Fonts::face_of(family, bold, italic), regular);
            }
        }
        for family in [Family::Nunito, Family::Assistant] {
            let regular = Fonts::face_of(family, false, false);
            let bold = Fonts::face_of(family, true, false);
            assert_ne!(regular, bold);
            assert_eq!(Fonts::face_of(family, false, true), regular);
            assert_eq!(Fonts::face_of(family, true, true), bold);
        }
    }

    #[test]
    fn liberation_faces_keep_their_places() {
        assert_eq!(Fonts::face_of(Family::Sans, false, false), 0);
        assert_eq!(Fonts::face_of(Family::Serif, true, false), 5);
        assert_eq!(Fonts::face_of(Family::Mono, true, true), 11);
        assert_eq!(bundled_face_data(Family::Sans, true, false), FACE_DATA[1]);
    }

    #[test]
    fn woff2_faces_decompress_to_truetype() {
        for family in [Family::Excalifont, Family::Virgil] {
            let data = bundled_face_data(family, false, false);
            assert_eq!(&data[..4], [0, 1, 0, 0], "{family:?}");
        }
    }
}
