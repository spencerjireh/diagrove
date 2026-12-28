//! How values are written (07, "Style keys", "Text", "Notes"): numbers, colours,
//! labels, font names and the text of notes and attributes.

/// Rounded to two decimals, halves away from zero; `-0` is `0`.
pub(crate) fn round2(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    // From here on every float is a whole number already.
    if v.abs() >= 4_503_599_627_370_496.0 {
        return v;
    }
    let r = (v * 100.0).round() / 100.0;
    if r == 0.0 {
        0.0
    } else {
        r
    }
}

/// A number as styles and notes hold it: two decimals at most, no trailing zeros, no
/// trailing point, no exponent.
pub(crate) fn number(v: f64) -> String {
    format!("{}", round2(v))
}

/// `#rgb`, `#rgba`, `#rrggbb` and `#rrggbbaa` as lower-case `#rrggbb`, `transparent`
/// as `none`; `None` for anything else.
pub(crate) fn colour(value: &str) -> Option<String> {
    if value == "transparent" {
        return Some("none".to_owned());
    }
    let digits = value.strip_prefix('#')?;
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let lower = digits.to_ascii_lowercase();
    match lower.len() {
        3 | 4 => {
            let mut out = String::from("#");
            for c in lower.chars().take(3) {
                out.push(c);
                out.push(c);
            }
            Some(out)
        }
        6 | 8 => Some(format!("#{}", &lower[..6])),
        _ => None,
    }
}

/// A character that is never written: a control character (U+0000 to U+001F and
/// U+007F to U+009F; tab and the line breaks included) or U+FFFE or U+FFFF.
fn unwritten(c: char) -> bool {
    c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}')
}

/// Text as an HTML label: `&`, `<` and `>` escaped, line breaks as `<br>`, other
/// control characters removed.
pub(crate) fn label(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str("<br>");
            }
            '\n' => out.push_str("<br>"),
            c if unwritten(c) => {}
            c => out.push(c),
        }
    }
    out
}

/// An element's id or link as an attribute of its cell: as given, except that every
/// control character (tab, line feed and carriage return included), U+FFFE and
/// U+FFFF is written as `?`.
pub(crate) fn attribute(text: &str) -> String {
    text.chars()
        .map(|c| if unwritten(c) { '?' } else { c })
        .collect()
}

/// Text inside a note: control characters as `?`, so that a note stays one line.
pub(crate) fn in_note(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

/// The font a `fontFamily` number names.
pub(crate) fn font_family(n: f64) -> &'static str {
    const NAMES: [(f64, &str); 9] = [
        (1.0, "Virgil"),
        (2.0, "Helvetica"),
        (3.0, "Cascadia"),
        (5.0, "Excalifont"),
        (6.0, "Nunito"),
        (7.0, "Lilita One"),
        (8.0, "Comic Shanns"),
        (9.0, "Liberation Sans"),
        (10.0, "Assistant"),
    ];
    NAMES
        .iter()
        .find(|(k, _)| *k == n)
        .map_or("Excalifont", |(_, name)| name)
}

/// The marker and fill of an arrowhead (07, "Edges").
pub(crate) fn arrowhead(head: Option<&str>) -> (&'static str, u8) {
    match head {
        None => ("none", 0),
        Some("bar") => ("baseDash", 0),
        Some("circle" | "dot") => ("oval", 1),
        Some("circle_outline") => ("oval", 0),
        Some("triangle") => ("block", 1),
        Some("triangle_outline") => ("block", 0),
        Some("diamond") => ("diamond", 1),
        Some("diamond_outline") => ("diamond", 0),
        Some("cardinality_one" | "crowfoot_one") => ("ERone", 0),
        Some("cardinality_many" | "crowfoot_many") => ("ERmany", 0),
        Some("cardinality_one_or_many" | "crowfoot_one_or_many") => ("ERoneToMany", 0),
        Some("cardinality_exactly_one") => ("ERmandOne", 0),
        Some("cardinality_zero_or_one") => ("ERzeroToOne", 0),
        Some("cardinality_zero_or_many") => ("ERzeroToMany", 0),
        Some(_) => ("open", 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        for (v, want) in [
            (0.0, "0"),
            (-0.0, "0"),
            (-0.001, "0"),
            (1.0, "1"),
            (1.5, "1.5"),
            (1.25, "1.25"),
            (0.125, "0.13"),
            (-0.125, "-0.13"),
            (0.375, "0.38"),
            (10.10, "10.1"),
            (99.999, "100"),
            (1e9, "1000000000"),
            (1234567890.126, "1234567890.13"),
            (1e21, "1000000000000000000000"),
            (f64::NAN, "0"),
            (f64::INFINITY, "0"),
        ] {
            assert_eq!(number(v), want, "{v}");
        }
    }

    #[test]
    fn colours() {
        assert_eq!(colour("#AbC").as_deref(), Some("#aabbcc"));
        assert_eq!(colour("#abcd").as_deref(), Some("#aabbcc"));
        assert_eq!(colour("#1E1e1F").as_deref(), Some("#1e1e1f"));
        assert_eq!(colour("#11223344").as_deref(), Some("#112233"));
        assert_eq!(colour("transparent").as_deref(), Some("none"));
        for bad in [
            "",
            "#",
            "#12",
            "#12345",
            "#1234567",
            "#123456789",
            "red",
            "Transparent",
            "none",
            " #fff",
            "#ggg",
            "rgb(0,0,0)",
            "#ｆｆｆ",
        ] {
            assert_eq!(colour(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn labels() {
        assert_eq!(label("a & b < c > d"), "a &amp; b &lt; c &gt; d");
        assert_eq!(label("1\n2\r\n3\r4\n\r5"), "1<br>2<br>3<br>4<br><br>5");
        assert_eq!(label("a\tb\u{0}c\u{7f}d\u{85}e\u{ffff}f"), "abcdef");
        assert_eq!(label("\"quoted\" 'x' é 漢"), "\"quoted\" 'x' é 漢");
    }

    #[test]
    fn attributes_and_notes() {
        assert_eq!(attribute("a\u{1}b\tc\nd\u{fffe}e"), "a?b?c?d?e");
        assert_eq!(attribute("nl\n1\ttab"), "nl?1?tab");
        assert_eq!(
            attribute("https://x.test/a?b\tc?d?"),
            "https://x.test/a?b?c?d?"
        );
        assert_eq!(
            attribute("\r\u{0}\u{1f}\u{7f}\u{80}\u{9f}\u{ffff}"),
            "???????"
        );
        assert_eq!(
            attribute("\u{a0} \u{2028}\u{fffd}é"),
            "\u{a0} \u{2028}\u{fffd}é"
        );
        assert_eq!(in_note("a\u{1}b\tc\nd\u{fffe}e"), "a?b?c?d\u{fffe}e");
    }

    #[test]
    fn fonts_and_arrowheads() {
        assert_eq!(font_family(1.0), "Virgil");
        assert_eq!(font_family(7.0), "Lilita One");
        assert_eq!(font_family(4.0), "Excalifont");
        assert_eq!(font_family(1.5), "Excalifont");
        assert_eq!(arrowhead(None), ("none", 0));
        assert_eq!(arrowhead(Some("arrow")), ("open", 0));
        assert_eq!(arrowhead(Some("something new")), ("open", 0));
        assert_eq!(arrowhead(Some("dot")), ("oval", 1));
        assert_eq!(arrowhead(Some("crowfoot_one_or_many")), ("ERoneToMany", 0));
        assert_eq!(arrowhead(Some("cardinality_exactly_one")), ("ERmandOne", 0));
    }
}
