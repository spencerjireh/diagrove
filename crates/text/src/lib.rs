//! Text shaping and layout (docs/specs/05-rendering-and-text.md).
//!
//! Plain text only in this version: shaping, greedy word wrap and line metrics that
//! follow a browser's line box model, with glyphs emitted as vector outlines. Fonts
//! are bundled; no system font lookup happens, so output is identical everywhere.

use diagrove_geom::{Path, Point};
use harfrust::{Buffer, ShapeOptions, ShaperFont};
use skrifa::font::glyph::outline::{DrawMemory, DrawOptions, PathContourStart};
use skrifa::GlyphId;

#[cfg(test)]
mod chromium_cases;
mod css;
mod font;
pub mod html;
mod inline;
mod layout;
mod linebreak;
mod paint;
pub mod rich;
mod style;
mod table;

use font::Sink;
pub use font::{bundled_face_data, Family, FamilyMatch, Fonts};

/// Line height as a multiple of the font size (draw.io's `mxConstants.LINE_HEIGHT`).
pub const LINE_HEIGHT: f64 = 1.2;

#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug)]
struct Glyph {
    id: u16,
    /// Pen position of the glyph origin, relative to the line start.
    x: f64,
    x_offset: f64,
    y_offset: f64,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub width: f64,
    glyphs: Vec<Glyph>,
}

/// A laid-out block of text.
#[derive(Clone, Debug)]
pub struct Layout {
    pub lines: Vec<Line>,
    /// Width of the widest line.
    pub width: f64,
    /// Total height: number of lines times the line height.
    pub height: f64,
    pub line_height: f64,
    /// Distance from the top of a line box to its baseline.
    pub baseline: f64,
    /// The font's ascent and descent at this size, rounded to whole pixels as
    /// browsers do.
    pub ascent: f64,
    pub descent: f64,
    size: f64,
    face: usize,
}

impl Fonts {
    /// Whether `family` (a CSS-style family list) resolves to a bundled family
    /// the way the reference environment resolves it, or names a bundled family
    /// that environment does not have.
    pub fn has_family(family: &str) -> bool {
        family.trim().is_empty() || font::resolve_family(family).is_faithful()
    }

    fn face_index(style: &TextStyle) -> usize {
        usize::from(style.bold) + 2 * usize::from(style.italic)
    }

    /// Lays out `text`, breaking at newlines and, when `wrap_width` is given, at
    /// spaces so that lines fit the width where possible.
    pub fn layout(&self, text: &str, style: &TextStyle, wrap_width: Option<f64>) -> Layout {
        let face_idx = Self::face_index(style);
        let face = self.face(face_idx);
        let scale = style.size / face.units_per_em;

        // Shaping runs in font units; positions are scaled afterwards.
        let shaper = ShaperFont::new(&face.font);
        let mut lines = Vec::new();
        for paragraph in text.split('\n') {
            Self::layout_paragraph(&shaper, paragraph, scale, wrap_width, &mut lines);
        }

        // Browsers round the font's ascent and descent to whole pixels and centre the
        // resulting content area in the line box.
        let ascent = (face.ascent * scale).round();
        let descent = (face.descent * scale).round();
        let line_height = style.size * LINE_HEIGHT;
        let baseline = (line_height - (ascent + descent)) / 2.0 + ascent;

        let width = lines.iter().map(|l: &Line| l.width).fold(0.0, f64::max);
        Layout {
            height: line_height * lines.len() as f64,
            lines,
            width,
            line_height,
            baseline,
            ascent,
            descent,
            size: style.size,
            face: face_idx,
        }
    }

    fn layout_paragraph(
        shaper: &ShaperFont<'_, '_>,
        paragraph: &str,
        scale: f64,
        wrap_width: Option<f64>,
        out: &mut Vec<Line>,
    ) {
        let mut buffer = Buffer::new();
        buffer.push_str(paragraph);
        buffer.guess_segment_properties();
        // Shaping fails only on a buffer that is already shaped or has no direction,
        // and neither can happen here; the line is then laid out with no glyphs.
        let shaped = harfrust::shape(shaper, &mut buffer, ShapeOptions::new()).is_ok();
        let (infos, positions) = if shaped {
            (buffer.glyph_infos(), buffer.glyph_positions())
        } else {
            (&[][..], &[][..])
        };
        let bytes = paragraph.as_bytes();

        struct Item {
            id: u16,
            advance: f64,
            x_offset: f64,
            y_offset: f64,
            space: bool,
        }
        let items: Vec<Item> = infos
            .iter()
            .zip(positions)
            .map(|(info, pos)| Item {
                id: info.glyph_id as u16,
                advance: f64::from(pos.x_advance) * scale,
                x_offset: f64::from(pos.x_offset) * scale,
                y_offset: f64::from(pos.y_offset) * scale,
                space: bytes.get(info.cluster as usize) == Some(&b' '),
            })
            .collect();

        let emit = |range: std::ops::Range<usize>, out: &mut Vec<Line>| {
            // Trailing spaces hang: they do not count towards the line width.
            let mut end = range.end;
            while end > range.start && items[end - 1].space {
                end -= 1;
            }
            let mut x = 0.0;
            let mut glyphs = Vec::with_capacity(end - range.start);
            for item in &items[range.start..end] {
                if !item.space {
                    glyphs.push(Glyph {
                        id: item.id,
                        x,
                        x_offset: item.x_offset,
                        y_offset: item.y_offset,
                    });
                }
                x += item.advance;
            }
            out.push(Line { width: x, glyphs });
        };

        let Some(limit) = wrap_width else {
            emit(0..items.len(), out);
            return;
        };

        let mut line_start = 0;
        let mut width = 0.0; // width of the current line up to `i`
        let mut last_break: Option<(usize, f64)> = None; // (index after the space, width before it)
        let mut i = 0;
        while i < items.len() {
            let item = &items[i];
            if item.space {
                last_break = Some((i + 1, width));
                width += item.advance;
                i += 1;
                continue;
            }
            // A small tolerance avoids breaking a line that fits exactly.
            if width + item.advance > limit + 1e-6 {
                if let Some((after_space, _)) = last_break {
                    if after_space > line_start {
                        emit(line_start..after_space, out);
                        line_start = after_space;
                        last_break = None;
                        width = 0.0;
                        i = line_start;
                        continue;
                    }
                }
                // No break opportunity: the word overflows, as it does in a browser.
            }
            width += item.advance;
            i += 1;
        }
        emit(line_start..items.len(), out);
    }

    /// Converts a layout to glyph outlines.
    ///
    /// `anchor_x` is the left edge, centre or right edge of every line depending on
    /// `align`; `top` is the top of the first line box.
    pub fn outline(&self, layout: &Layout, anchor_x: f64, top: f64, align: Align) -> Path {
        let face = self.face(layout.face);
        let scale = layout.size / face.units_per_em;
        let outlines = face.font.outline_glyphs();
        // No size and no hinting: outlines come out in font units, exactly as stored,
        // and the sink scales them. A contour whose first point is off-curve starts
        // at its second point, which keeps the emitted paths the same as they were
        // with the previous font parser.
        let options = DrawOptions::new().with_contour_start(PathContourStart::ScanForward);
        let mut path = Path::new();
        for (i, line) in layout.lines.iter().enumerate() {
            let start_x = match align {
                Align::Left => anchor_x,
                Align::Center => anchor_x - line.width / 2.0,
                Align::Right => anchor_x - line.width,
            };
            let baseline_y = top + layout.line_height * i as f64 + layout.baseline;
            for glyph in &line.glyphs {
                let mut sink = Sink {
                    path: &mut path,
                    scale,
                    origin: Point::new(
                        start_x + glyph.x + glyph.x_offset,
                        baseline_y - glyph.y_offset,
                    ),
                    start: (0.0, 0.0),
                    last: (0.0, 0.0),
                    curved: false,
                };
                // A glyph without an outline (a space, a missing glyph) draws nothing.
                if let Some(outline) = outlines.get(GlyphId::new(u32::from(glyph.id))) {
                    let _ = outline.draw(&options, DrawMemory::Scratch, &mut sink);
                }
            }
        }
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(size: f64) -> TextStyle {
        TextStyle {
            size,
            bold: false,
            italic: false,
        }
    }

    #[test]
    fn single_line_metrics() {
        let fonts = Fonts::bundled();
        let l = fonts.layout("Hello", &style(12.0), None);
        assert_eq!(l.lines.len(), 1);
        assert!((l.line_height - 14.4).abs() < 1e-9);
        assert!((l.height - 14.4).abs() < 1e-9);
        // Liberation Sans at 12px: ascent rounds to 11, descent to 3.
        assert!((l.baseline - 11.2).abs() < 1e-9);
        assert!(l.width > 20.0 && l.width < 40.0);
    }

    #[test]
    fn newline_and_wrap_break_lines() {
        let fonts = Fonts::bundled();
        assert_eq!(fonts.layout("a\nb", &style(12.0), None).lines.len(), 2);
        let one = fonts.layout("alpha beta gamma", &style(12.0), None);
        let wrapped = fonts.layout("alpha beta gamma", &style(12.0), Some(one.width * 0.6));
        assert!(wrapped.lines.len() >= 2);
        assert!(wrapped.width <= one.width * 0.6 + 1e-6);
        // Wide enough: no wrapping.
        assert_eq!(
            fonts
                .layout("alpha beta gamma", &style(12.0), Some(one.width))
                .lines
                .len(),
            1
        );
    }

    #[test]
    fn long_word_overflows_instead_of_breaking() {
        let fonts = Fonts::bundled();
        let l = fonts.layout("unbreakable", &style(12.0), Some(5.0));
        assert_eq!(l.lines.len(), 1);
    }

    #[test]
    fn bold_is_wider_and_outline_is_placed() {
        let fonts = Fonts::bundled();
        let regular = fonts.layout("Width", &style(12.0), None);
        let bold = fonts.layout(
            "Width",
            &TextStyle {
                size: 12.0,
                bold: true,
                italic: false,
            },
            None,
        );
        assert!(bold.width > regular.width);
        let path = fonts.outline(&regular, 100.0, 50.0, Align::Center);
        let b = path.bounds().unwrap();
        assert!((b.center().x - 100.0).abs() < 2.0);
        assert!(b.y >= 50.0 && b.bottom() <= 50.0 + regular.height);
    }

    #[test]
    fn kerning_is_applied() {
        let fonts = Fonts::bundled();
        let width = |text| fonts.layout(text, &style(12.0), None).width;
        assert!(width("AV") < width("A") + width("V"));
    }

    // The two tests below pin the shape of emitted outlines, which the SVG output
    // repeats verbatim: contours close with an explicit edge, and a contour whose
    // first point is off-curve starts at its second point.

    #[test]
    fn contours_close_with_an_explicit_edge() {
        use diagrove_geom::PathEl;
        let fonts = Fonts::bundled();
        // A lowercase L in Liberation Sans is one rectangle.
        let layout = fonts.layout("l", &style(12.0), None);
        let path = fonts.outline(&layout, 0.0, 0.0, Align::Left);
        assert_eq!(path.els.len(), 6);
        let PathEl::MoveTo(start) = path.els[0] else {
            panic!("outline starts with a move");
        };
        assert_eq!(path.els[4], PathEl::LineTo(start));
        assert_eq!(path.els[5], PathEl::Close);
    }

    #[test]
    fn off_curve_contour_start_scans_forward() {
        use diagrove_geom::PathEl;
        let fonts = Fonts::bundled();
        // At 2048px one font unit is one pixel. The outer contour of the superscript
        // five begins with an off-curve point.
        let layout = fonts.layout("\u{2075}", &style(2048.0), None);
        let path = fonts.outline(&layout, 0.0, 0.0, Align::Left);
        let PathEl::MoveTo(start) = path.els[0] else {
            panic!("outline starts with a move");
        };
        assert_eq!(start.x, 552.5);
    }

    #[test]
    fn family_support() {
        assert!(Fonts::has_family("Helvetica"));
        assert!(Fonts::has_family("Arial, sans-serif"));
        assert!(!Fonts::has_family("Comic Sans MS"));
        for family in [
            "Excalifont",
            "Virgil",
            "Cascadia",
            "cascadia code",
            "Nunito",
            "Lilita One",
            "Comic Shanns",
            "ASSISTANT",
        ] {
            assert!(Fonts::has_family(family), "{family}");
        }
    }
}
