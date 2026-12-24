//! SVG output of the paint attributes that need a definition: gradient fills and
//! drop shadows (docs/specs/05-rendering-and-text.md, "Paint").
//!
//! A definition is written just before its first use, with an id derived from its
//! content, so equal paints share one definition and fragments written by
//! separate calls into one document agree on the ids.

use std::collections::HashSet;
use std::fmt::Write as _;

use diagrove_geom::Rect;
use diagrove_scene::{Gradient, GradientKind, Shadow};
use diagrove_style::Color;

use crate::num;

/// The definitions already written by one writer.
#[derive(Default)]
pub(crate) struct Defs {
    seen: HashSet<String>,
}

/// FNV-1a, enough to name a definition after its content.
fn content_id(prefix: &str, body: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in body.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{prefix}{hash:016x}")
}

fn stop(offset: u8, c: Color) -> String {
    let mut s = format!(
        "<stop offset=\"{offset}\" stop-color=\"#{:02x}{:02x}{:02x}\"",
        c.r, c.g, c.b
    );
    if c.a != 255 {
        let _ = write!(s, " stop-opacity=\"{}\"", num(f64::from(c.a) / 255.0));
    }
    s.push_str("/>");
    s
}

impl Defs {
    fn define(&mut self, out: &mut String, id: &str, element: &str) {
        if self.seen.insert(id.to_owned()) {
            let _ = writeln!(out, "  <defs>{element}</defs>");
        }
    }

    /// Writes the definition of `gradient` if this writer has not yet, and returns
    /// its id.
    pub(crate) fn gradient(&mut self, out: &mut String, gradient: &Gradient) -> String {
        let m = gradient.unit_to_page;
        let transform = format!(
            "gradientUnits=\"userSpaceOnUse\" gradientTransform=\"matrix({} {} {} {} {} {})\"",
            num(m.a),
            num(m.b),
            num(m.c),
            num(m.d),
            num(m.e),
            num(m.f)
        );
        let stops = format!("{}{}", stop(0, gradient.start), stop(1, gradient.end));
        let (tag, shape) = match gradient.kind {
            GradientKind::Linear { from, to } => (
                "linearGradient",
                format!(
                    "x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"",
                    num(from.x),
                    num(from.y),
                    num(to.x),
                    num(to.y)
                ),
            ),
            GradientKind::Radial => (
                "radialGradient",
                "cx=\"0.5\" cy=\"0.5\" r=\"0.5\"".to_owned(),
            ),
        };
        let body = format!("{tag} {shape} {transform}>{stops}");
        let id = content_id("g", &body);
        self.define(
            out,
            &id,
            &format!("<{tag} id=\"{id}\" {shape} {transform}>{stops}</{tag}>"),
        );
        id
    }

    /// Writes the filter that casts `shadow` within `region` (page coordinates) if
    /// this writer has not yet, and returns its id.
    pub(crate) fn shadow(&mut self, out: &mut String, shadow: &Shadow, region: Rect) -> String {
        let c = shadow.color;
        let body = format!(
            "x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" filterUnits=\"userSpaceOnUse\">\
             <feDropShadow dx=\"{}\" dy=\"{}\" stdDeviation=\"{}\" \
             flood-color=\"#{:02x}{:02x}{:02x}\" flood-opacity=\"{}\"/>",
            num(region.x),
            num(region.y),
            num(region.width),
            num(region.height),
            num(shadow.dx),
            num(shadow.dy),
            num(shadow.blur.max(0.0)),
            c.r,
            c.g,
            c.b,
            num(f64::from(c.a) / 255.0)
        );
        let id = content_id("s", &body);
        self.define(out, &id, &format!("<filter id=\"{id}\" {body}</filter>"));
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use diagrove_geom::{Affine, Point};

    fn gradient() -> Gradient {
        Gradient {
            kind: GradientKind::Linear {
                from: Point::new(0.0, 0.0),
                to: Point::new(0.0, 1.0),
            },
            start: Color::rgb(255, 255, 255),
            end: Color::rgb(0, 0, 255).with_opacity(0.5),
            unit_to_page: Affine::scale(120.0, 60.0).then(&Affine::translate(40.0, 40.0)),
        }
    }

    #[test]
    fn a_gradient_is_defined_once_and_named_by_content() {
        let mut defs = Defs::default();
        let mut out = String::new();
        let first = defs.gradient(&mut out, &gradient());
        let second = defs.gradient(&mut out, &gradient());
        assert_eq!(first, second);
        assert_eq!(out.matches("<linearGradient").count(), 1);
        assert!(out.contains("gradientTransform=\"matrix(120 0 0 60 40 40)\""));
        assert!(out.contains("stop-opacity=\"0.5"));

        let mut other = gradient();
        other.kind = GradientKind::Radial;
        let third = defs.gradient(&mut out, &other);
        assert_ne!(first, third);
        assert!(out.contains("<radialGradient"));
        // A second writer names the same gradient the same way.
        let again = Defs::default().gradient(&mut String::new(), &gradient());
        assert_eq!(first, again);
    }

    #[test]
    fn a_shadow_filter_names_its_region() {
        let shadow = Shadow {
            dx: 2.0,
            dy: 3.0,
            blur: 2.0,
            color: Color::BLACK.with_opacity(0.25),
        };
        let mut out = String::new();
        let id = Defs::default().shadow(&mut out, &shadow, Rect::new(10.0, 20.0, 100.0, 50.0));
        assert!(out.contains(&format!("<filter id=\"{id}\" x=\"10\" y=\"20\"")));
        assert!(out.contains("<feDropShadow dx=\"2\" dy=\"3\" stdDeviation=\"2\""));
        assert!(out.contains("flood-opacity=\"0.25"));
    }
}
