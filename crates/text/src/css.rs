//! Inline CSS: declaration lists, colours and lengths.

/// A colour with straight alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const BLACK: Rgba = Rgba::rgb(0, 0, 0);
    pub const TRANSPARENT: Rgba = Rgba {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }
}

/// Splits a `style` attribute into (property, value) pairs. Property names are
/// lower-cased, `!important` is dropped, and separators inside parentheses or quotes
/// do not split.
pub(crate) fn declarations(style: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for part in split_top(style, ';') {
        let Some(colon) = find_top(part, ':') else {
            continue;
        };
        let name = part[..colon].trim().to_ascii_lowercase();
        let mut value = part[colon + 1..].trim();
        if let Some(at) = value.to_ascii_lowercase().rfind("!important") {
            value = value[..at].trim();
        }
        if !name.is_empty() && !value.is_empty() {
            out.push((name, value.to_owned()));
        }
    }
    out
}

fn find_top(s: &str, sep: char) -> Option<usize> {
    let mut depth = 0u32;
    let mut quote: Option<char> = None;
    for (i, c) in s.char_indices() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
            }
            None => match c {
                '"' | '\'' => quote = Some(c),
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                _ if c == sep && depth == 0 => return Some(i),
                _ => {}
            },
        }
    }
    None
}

/// Splits at `sep` outside parentheses and quotes.
pub(crate) fn split_top(s: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(at) = find_top(rest, sep) {
        out.push(&rest[..at]);
        rest = &rest[at + sep.len_utf8()..];
    }
    out.push(rest);
    out
}

/// Splits a value at top-level whitespace.
pub(crate) fn words(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0u32;
    let mut quote: Option<char> = None;
    let mut start: Option<usize> = None;
    for (i, c) in s.char_indices() {
        let is_space = c.is_ascii_whitespace() && depth == 0 && quote.is_none();
        if is_space {
            if let Some(from) = start.take() {
                out.push(&s[from..i]);
            }
            continue;
        }
        if start.is_none() {
            start = Some(i);
        }
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
            }
            None => match c {
                '"' | '\'' => quote = Some(c),
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                _ => {}
            },
        }
    }
    if let Some(from) = start {
        out.push(&s[from..]);
    }
    out
}

/// A CSS length before it is resolved against a font size or a containing block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Length {
    Px(f64),
    Em(f64),
    Percent(f64),
}

impl Length {
    /// Pixels, with percentages resolved against `base` when it is known.
    pub fn resolve(self, font_size: f64, base: Option<f64>) -> Option<f64> {
        match self {
            Length::Px(v) => Some(v),
            Length::Em(v) => Some(v * font_size),
            Length::Percent(v) => base.map(|b| b * v / 100.0),
        }
    }
}

/// Parses a number with an optional unit. A bare number is pixels when
/// `unitless_px` is set (HTML attributes, and zero in CSS).
pub(crate) fn length(value: &str, unitless_px: bool) -> Option<Length> {
    let v = value.trim().to_ascii_lowercase();
    let split = v
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e')))
        .unwrap_or(v.len());
    // "1e" and "em" both start with 'e': back off when the number does not parse.
    let (mut number, mut unit) = v.split_at(split);
    if number.ends_with('e') {
        number = &number[..number.len() - 1];
        unit = &v[number.len()..];
    }
    let n: f64 = number.parse().ok()?;
    if !n.is_finite() {
        return None;
    }
    Some(match unit.trim() {
        "px" => Length::Px(n),
        "" if unitless_px || n == 0.0 => Length::Px(n),
        "pt" => Length::Px(n * 96.0 / 72.0),
        "pc" => Length::Px(n * 16.0),
        "in" => Length::Px(n * 96.0),
        "cm" => Length::Px(n * 96.0 / 2.54),
        "mm" => Length::Px(n * 96.0 / 25.4),
        "q" => Length::Px(n * 96.0 / 101.6),
        "em" => Length::Em(n),
        // The root font size of the export page is the browser default.
        "rem" => Length::Px(n * 16.0),
        "ex" => Length::Em(n * 0.5),
        "ch" => Length::Em(n * 0.5),
        "%" => Length::Percent(n),
        _ => return None,
    })
}

/// Parses a CSS colour. `light-dark(a, b)` yields `a` (the export is rendered in the
/// light scheme) and `var(--x, fallback)` yields the fallback. Returns `None` for
/// values that are not colours, including `currentcolor` and `inherit`.
pub(crate) fn color(value: &str) -> Option<Rgba> {
    let v = value.trim();
    let lower = v.to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix('#') {
        return hex_color(hex);
    }
    if let Some(open) = lower.find('(') {
        let name = lower[..open].trim();
        let inner = lower[open + 1..]
            .strip_suffix(')')
            .unwrap_or(&lower[open + 1..]);
        return match name {
            "rgb" | "rgba" => {
                let parts = components(inner);
                if parts.len() < 3 {
                    return None;
                }
                let channel = |s: &str| -> Option<u8> {
                    let n = if let Some(p) = s.strip_suffix('%') {
                        p.trim().parse::<f64>().ok()? * 2.55
                    } else {
                        s.parse::<f64>().ok()?
                    };
                    Some(n.round().clamp(0.0, 255.0) as u8)
                };
                Some(Rgba {
                    r: channel(parts[0])?,
                    g: channel(parts[1])?,
                    b: channel(parts[2])?,
                    a: parts.get(3).map_or(Some(255), |s| alpha(s))?,
                })
            }
            "hsl" | "hsla" => {
                let parts = components(inner);
                if parts.len() < 3 {
                    return None;
                }
                let h = parts[0].trim_end_matches("deg").parse::<f64>().ok()?;
                let s = parts[1].trim_end_matches('%').parse::<f64>().ok()? / 100.0;
                let l = parts[2].trim_end_matches('%').parse::<f64>().ok()? / 100.0;
                let (r, g, b) = hsl_to_rgb(h, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
                Some(Rgba {
                    r,
                    g,
                    b,
                    a: parts.get(3).map_or(Some(255), |s| alpha(s))?,
                })
            }
            "light-dark" => split_top(inner, ',').first().and_then(|first| color(first)),
            "var" => split_top(inner, ',')
                .get(1)
                .and_then(|fallback| color(fallback)),
            _ => None,
        };
    }
    if lower == "transparent" {
        return Some(Rgba::TRANSPARENT);
    }
    NAMED
        .binary_search_by(|(name, _)| name.cmp(&lower.as_str()))
        .ok()
        .map(|i| {
            let rgb = NAMED[i].1;
            Rgba::rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
        })
}

/// A colour from an HTML attribute (`<font color>`, `bgcolor`): CSS colours, plus hex
/// digits without the leading '#'.
pub(crate) fn legacy_color(value: &str) -> Option<Rgba> {
    let v = value.trim();
    color(v).or_else(|| {
        (matches!(v.len(), 3 | 6) && v.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| hex_color(&v.to_ascii_lowercase()))
            .flatten()
    })
}

fn components(inner: &str) -> Vec<&str> {
    inner
        .split([',', '/', ' '])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}

fn alpha(s: &str) -> Option<u8> {
    let n = if let Some(p) = s.strip_suffix('%') {
        p.trim().parse::<f64>().ok()? / 100.0
    } else {
        s.parse::<f64>().ok()?
    };
    Some((n.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn hex_color(hex: &str) -> Option<Rgba> {
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let digit = |i: usize| u8::from_str_radix(&hex[i..=i], 16).ok();
    let pair = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some(match hex.len() {
        3 => Rgba::rgb(digit(0)? * 17, digit(1)? * 17, digit(2)? * 17),
        4 => Rgba {
            r: digit(0)? * 17,
            g: digit(1)? * 17,
            b: digit(2)? * 17,
            a: digit(3)? * 17,
        },
        6 => Rgba::rgb(pair(0)?, pair(2)?, pair(4)?),
        8 => Rgba {
            r: pair(0)?,
            g: pair(2)?,
            b: pair(4)?,
            a: pair(6)?,
        },
        _ => return None,
    })
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> (u8, u8, u8) {
    let h = h.rem_euclid(360.0) / 360.0;
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let channel = |mut t: f64| {
        t = t.rem_euclid(1.0);
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (v * 255.0).round().clamp(0.0, 255.0) as u8
    };
    (channel(h + 1.0 / 3.0), channel(h), channel(h - 1.0 / 3.0))
}

/// CSS named colours, sorted by name.
const NAMED: &[(&str, u32)] = &[
    ("aliceblue", 0xf0f8ff),
    ("antiquewhite", 0xfaebd7),
    ("aqua", 0x00ffff),
    ("aquamarine", 0x7fffd4),
    ("azure", 0xf0ffff),
    ("beige", 0xf5f5dc),
    ("bisque", 0xffe4c4),
    ("black", 0x000000),
    ("blanchedalmond", 0xffebcd),
    ("blue", 0x0000ff),
    ("blueviolet", 0x8a2be2),
    ("brown", 0xa52a2a),
    ("burlywood", 0xdeb887),
    ("cadetblue", 0x5f9ea0),
    ("chartreuse", 0x7fff00),
    ("chocolate", 0xd2691e),
    ("coral", 0xff7f50),
    ("cornflowerblue", 0x6495ed),
    ("cornsilk", 0xfff8dc),
    ("crimson", 0xdc143c),
    ("cyan", 0x00ffff),
    ("darkblue", 0x00008b),
    ("darkcyan", 0x008b8b),
    ("darkgoldenrod", 0xb8860b),
    ("darkgray", 0xa9a9a9),
    ("darkgreen", 0x006400),
    ("darkgrey", 0xa9a9a9),
    ("darkkhaki", 0xbdb76b),
    ("darkmagenta", 0x8b008b),
    ("darkolivegreen", 0x556b2f),
    ("darkorange", 0xff8c00),
    ("darkorchid", 0x9932cc),
    ("darkred", 0x8b0000),
    ("darksalmon", 0xe9967a),
    ("darkseagreen", 0x8fbc8f),
    ("darkslateblue", 0x483d8b),
    ("darkslategray", 0x2f4f4f),
    ("darkslategrey", 0x2f4f4f),
    ("darkturquoise", 0x00ced1),
    ("darkviolet", 0x9400d3),
    ("deeppink", 0xff1493),
    ("deepskyblue", 0x00bfff),
    ("dimgray", 0x696969),
    ("dimgrey", 0x696969),
    ("dodgerblue", 0x1e90ff),
    ("firebrick", 0xb22222),
    ("floralwhite", 0xfffaf0),
    ("forestgreen", 0x228b22),
    ("fuchsia", 0xff00ff),
    ("gainsboro", 0xdcdcdc),
    ("ghostwhite", 0xf8f8ff),
    ("gold", 0xffd700),
    ("goldenrod", 0xdaa520),
    ("gray", 0x808080),
    ("green", 0x008000),
    ("greenyellow", 0xadff2f),
    ("grey", 0x808080),
    ("honeydew", 0xf0fff0),
    ("hotpink", 0xff69b4),
    ("indianred", 0xcd5c5c),
    ("indigo", 0x4b0082),
    ("ivory", 0xfffff0),
    ("khaki", 0xf0e68c),
    ("lavender", 0xe6e6fa),
    ("lavenderblush", 0xfff0f5),
    ("lawngreen", 0x7cfc00),
    ("lemonchiffon", 0xfffacd),
    ("lightblue", 0xadd8e6),
    ("lightcoral", 0xf08080),
    ("lightcyan", 0xe0ffff),
    ("lightgoldenrodyellow", 0xfafad2),
    ("lightgray", 0xd3d3d3),
    ("lightgreen", 0x90ee90),
    ("lightgrey", 0xd3d3d3),
    ("lightpink", 0xffb6c1),
    ("lightsalmon", 0xffa07a),
    ("lightseagreen", 0x20b2aa),
    ("lightskyblue", 0x87cefa),
    ("lightslategray", 0x778899),
    ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xb0c4de),
    ("lightyellow", 0xffffe0),
    ("lime", 0x00ff00),
    ("limegreen", 0x32cd32),
    ("linen", 0xfaf0e6),
    ("magenta", 0xff00ff),
    ("maroon", 0x800000),
    ("mediumaquamarine", 0x66cdaa),
    ("mediumblue", 0x0000cd),
    ("mediumorchid", 0xba55d3),
    ("mediumpurple", 0x9370db),
    ("mediumseagreen", 0x3cb371),
    ("mediumslateblue", 0x7b68ee),
    ("mediumspringgreen", 0x00fa9a),
    ("mediumturquoise", 0x48d1cc),
    ("mediumvioletred", 0xc71585),
    ("midnightblue", 0x191970),
    ("mintcream", 0xf5fffa),
    ("mistyrose", 0xffe4e1),
    ("moccasin", 0xffe4b5),
    ("navajowhite", 0xffdead),
    ("navy", 0x000080),
    ("oldlace", 0xfdf5e6),
    ("olive", 0x808000),
    ("olivedrab", 0x6b8e23),
    ("orange", 0xffa500),
    ("orangered", 0xff4500),
    ("orchid", 0xda70d6),
    ("palegoldenrod", 0xeee8aa),
    ("palegreen", 0x98fb98),
    ("paleturquoise", 0xafeeee),
    ("palevioletred", 0xdb7093),
    ("papayawhip", 0xffefd5),
    ("peachpuff", 0xffdab9),
    ("peru", 0xcd853f),
    ("pink", 0xffc0cb),
    ("plum", 0xdda0dd),
    ("powderblue", 0xb0e0e6),
    ("purple", 0x800080),
    ("rebeccapurple", 0x663399),
    ("red", 0xff0000),
    ("rosybrown", 0xbc8f8f),
    ("royalblue", 0x4169e1),
    ("saddlebrown", 0x8b4513),
    ("salmon", 0xfa8072),
    ("sandybrown", 0xf4a460),
    ("seagreen", 0x2e8b57),
    ("seashell", 0xfff5ee),
    ("sienna", 0xa0522d),
    ("silver", 0xc0c0c0),
    ("skyblue", 0x87ceeb),
    ("slateblue", 0x6a5acd),
    ("slategray", 0x708090),
    ("slategrey", 0x708090),
    ("snow", 0xfffafa),
    ("springgreen", 0x00ff7f),
    ("steelblue", 0x4682b4),
    ("tan", 0xd2b48c),
    ("teal", 0x008080),
    ("thistle", 0xd8bfd8),
    ("tomato", 0xff6347),
    ("turquoise", 0x40e0d0),
    ("violet", 0xee82ee),
    ("wheat", 0xf5deb3),
    ("white", 0xffffff),
    ("whitesmoke", 0xf5f5f5),
    ("yellow", 0xffff00),
    ("yellowgreen", 0x9acd32),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_colours_are_sorted() {
        assert!(NAMED.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn colours() {
        assert_eq!(color("#f00"), Some(Rgba::rgb(255, 0, 0)));
        assert_eq!(color("#00FF0080").map(|c| c.a), Some(128));
        assert_eq!(color("rgb(1, 2, 3)"), Some(Rgba::rgb(1, 2, 3)));
        assert_eq!(color("rgba(1 2 3 / 50%)").map(|c| c.a), Some(128));
        assert_eq!(color("RebeccaPurple"), Some(Rgba::rgb(0x66, 0x33, 0x99)));
        assert_eq!(color("hsl(120, 100%, 25%)"), Some(Rgba::rgb(0, 128, 0)));
        assert_eq!(
            color("light-dark(rgb(255, 0, 0), rgb(255, 144, 144))"),
            Some(Rgba::rgb(255, 0, 0))
        );
        assert_eq!(color("var(--x, #010203)"), Some(Rgba::rgb(1, 2, 3)));
        assert_eq!(color("inherit"), None);
        assert_eq!(legacy_color("ff0000"), Some(Rgba::rgb(255, 0, 0)));
    }

    #[test]
    fn lengths() {
        assert_eq!(length("12px", false), Some(Length::Px(12.0)));
        assert_eq!(length("1.5em", false), Some(Length::Em(1.5)));
        assert_eq!(length("10pt", false), Some(Length::Px(10.0 * 96.0 / 72.0)));
        assert_eq!(length("50%", false), Some(Length::Percent(50.0)));
        assert_eq!(length("0", false), Some(Length::Px(0.0)));
        assert_eq!(length("5", false), None);
        assert_eq!(length("5", true), Some(Length::Px(5.0)));
        assert_eq!(length("auto", false), None);
    }

    #[test]
    fn declaration_lists() {
        assert_eq!(
            declarations("Color: red; font-family: 'a;b', c ;background:url(x;y) ; ;bad"),
            vec![
                ("color".to_owned(), "red".to_owned()),
                ("font-family".to_owned(), "'a;b', c".to_owned()),
                ("background".to_owned(), "url(x;y)".to_owned()),
            ]
        );
        assert_eq!(
            declarations("color: red !important"),
            vec![("color".to_owned(), "red".to_owned())]
        );
    }
}
