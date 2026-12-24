//! CSS colour syntax, as far as draw.io styles use it.
//!
//! draw.io hands style colours to the browser as SVG paint, so every CSS colour
//! the browser reads is valid in a style: hexadecimal forms, `rgb()` and `hsl()`
//! with or without alpha, the named colours, and `light-dark(a, b)` whose first
//! value is the one drawn on a light page.

use crate::Color;

/// The CSS named colours, sorted by name, as `0xRRGGBB`.
const NAMED: [(&str, u32); 148] = [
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

/// Parses a CSS colour. `None` for anything the reference browser would reject.
pub(crate) fn parse(source: &str) -> Option<Color> {
    let s = source.trim();
    if let Some(hex) = s.strip_prefix('#') {
        return hex_color(hex);
    }
    let lower = s.to_ascii_lowercase();
    if let Some(inner) = function(&lower, "light-dark") {
        // The light value is drawn; the dark one only has to be present.
        let (light, _dark) = split_top_level(inner)?;
        return parse(light);
    }
    if let Some(inner) = function(&lower, "rgba").or_else(|| function(&lower, "rgb")) {
        let (values, alpha) = arguments(inner)?;
        let channel = |v: &str| -> Option<u8> {
            let n = match v.strip_suffix('%') {
                Some(p) => number(p)? * 255.0 / 100.0,
                None => number(v)?,
            };
            Some(n.clamp(0.0, 255.0).round() as u8)
        };
        return Some(Color {
            r: channel(values[0])?,
            g: channel(values[1])?,
            b: channel(values[2])?,
            a: alpha,
        });
    }
    if let Some(inner) = function(&lower, "hsla").or_else(|| function(&lower, "hsl")) {
        let (values, alpha) = arguments(inner)?;
        let hue = number(values[0].strip_suffix("deg").unwrap_or(values[0]))?;
        let percent = |v: &str| Some((number(v.strip_suffix('%')?)? / 100.0).clamp(0.0, 1.0));
        let (r, g, b) = hsl_to_rgb(hue, percent(values[1])?, percent(values[2])?);
        return Some(Color { r, g, b, a: alpha });
    }
    match lower.as_str() {
        "transparent" => Some(Color {
            r: 0,
            g: 0,
            b: 0,
            a: 0,
        }),
        // No element colour is set on the drawing, so this is the initial black.
        "currentcolor" => Some(Color::BLACK),
        name => NAMED.binary_search_by(|(n, _)| n.cmp(&name)).ok().map(|i| {
            let v = NAMED[i].1;
            Color::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
        }),
    }
}

fn hex_color(hex: &str) -> Option<Color> {
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = |i: usize, n: usize| u8::from_str_radix(hex.get(i..i + n)?, 16).ok();
    match hex.len() {
        3 => Some(Color::rgb(v(0, 1)? * 17, v(1, 1)? * 17, v(2, 1)? * 17)),
        4 => Some(Color {
            r: v(0, 1)? * 17,
            g: v(1, 1)? * 17,
            b: v(2, 1)? * 17,
            a: v(3, 1)? * 17,
        }),
        6 => Some(Color::rgb(v(0, 2)?, v(2, 2)?, v(4, 2)?)),
        8 => Some(Color {
            r: v(0, 2)?,
            g: v(2, 2)?,
            b: v(4, 2)?,
            a: v(6, 2)?,
        }),
        _ => None,
    }
}

/// The text between the parentheses of `name(...)`.
fn function<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    s.strip_prefix(name)?
        .trim_start()
        .strip_prefix('(')?
        .strip_suffix(')')
}

/// Splits `a, b` at the comma that is not inside parentheses.
fn split_top_level(s: &str) -> Option<(&str, &str)> {
    let mut depth = 0usize;
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.checked_sub(1)?,
            ',' if depth == 0 => return Some((&s[..i], &s[i + 1..])),
            _ => {}
        }
    }
    None
}

fn number(s: &str) -> Option<f64> {
    let s = s.trim();
    // Rust accepts words such as `inf` and `nan`; CSS does not.
    if s.is_empty()
        || !s
            .bytes()
            .all(|b| b.is_ascii_digit() || b"+-.e".contains(&b))
    {
        return None;
    }
    s.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// The three colour arguments and the alpha (255 when absent) of a colour
/// function, in either the comma form or the space form with `/ alpha`.
fn arguments(inner: &str) -> Option<([&str; 3], u8)> {
    let (colors, alpha) = match inner.split_once('/') {
        Some((c, a)) => (c, Some(a)),
        None => (inner, None),
    };
    let parts: Vec<&str> = colors
        .split(|c: char| c == ',' || c.is_ascii_whitespace())
        .filter(|p| !p.is_empty())
        .collect();
    let (values, alpha) = match (parts.as_slice(), alpha) {
        ([a, b, c], alpha) => ([*a, *b, *c], alpha),
        ([a, b, c, alpha], None) => ([*a, *b, *c], Some(*alpha)),
        _ => return None,
    };
    let alpha = match alpha.map(str::trim) {
        None => 255,
        Some(a) => {
            let v = match a.strip_suffix('%') {
                Some(p) => number(p)? / 100.0,
                None => number(a)?,
            };
            (v.clamp(0.0, 1.0) * 255.0).round() as u8
        }
    };
    Some((values, alpha))
}

fn hsl_to_rgb(hue: f64, s: f64, l: f64) -> (u8, u8, u8) {
    let h = hue.rem_euclid(360.0) / 30.0;
    let a = s * l.min(1.0 - l);
    let f = |n: f64| {
        let k = (n + h) % 12.0;
        let v = l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0);
        (v * 255.0).round().clamp(0.0, 255.0) as u8
    };
    (f(0.0), f(8.0), f(4.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_colours_are_sorted_and_found() {
        assert!(NAMED.windows(2).all(|w| w[0].0 < w[1].0));
        assert_eq!(parse("tomato"), Some(Color::rgb(255, 99, 71)));
        assert_eq!(parse("RebeccaPurple"), Some(Color::rgb(102, 51, 153)));
        assert_eq!(parse(" RED "), Some(Color::rgb(255, 0, 0)));
        assert_eq!(parse("bogus"), None);
        assert_eq!(parse("transparent").map(|c| c.a), Some(0));
    }

    #[test]
    fn hexadecimal_forms() {
        assert_eq!(parse("#F0A"), Some(Color::rgb(255, 0, 170)));
        assert_eq!(parse("#f0a8").map(|c| c.a), Some(0x88));
        assert_eq!(
            parse("#12345678"),
            Some(Color {
                r: 0x12,
                g: 0x34,
                b: 0x56,
                a: 0x78
            })
        );
        // Without the hash it is not a colour, and neither are other lengths.
        assert_eq!(parse("dae8fc"), None);
        assert_eq!(parse("#12345"), None);
        assert_eq!(parse("#+12345"), None);
        assert_eq!(parse("#"), None);
    }

    #[test]
    fn functions() {
        assert_eq!(parse("rgb(10,200,30)"), Some(Color::rgb(10, 200, 30)));
        assert_eq!(parse("rgb(10 200 30)"), Some(Color::rgb(10, 200, 30)));
        assert_eq!(parse("rgb(100%, 0%, 50%)"), Some(Color::rgb(255, 0, 128)));
        assert_eq!(
            parse("rgba(0,0,255,0.5)").map(|c| (c.b, c.a)),
            Some((255, 128))
        );
        assert_eq!(parse("rgb(0 0 255 / 50%)").map(|c| c.a), Some(128));
        assert_eq!(parse("hsl(120, 50%, 50%)"), Some(Color::rgb(64, 191, 64)));
        assert_eq!(parse("hsl(0deg 100% 50%)"), Some(Color::rgb(255, 0, 0)));
        assert_eq!(parse("rgb(1,2)"), None);
        assert_eq!(parse("rgb(a,b,c)"), None);
        assert_eq!(parse("rgb(inf,0,0)"), None);
        assert_eq!(parse("hsl(120, 50, 50)"), None);
    }

    #[test]
    fn light_dark_uses_the_light_value() {
        assert_eq!(
            parse("light-dark(#ff0000,#00ff00)"),
            Some(Color::rgb(255, 0, 0))
        );
        assert_eq!(parse("light-dark(blue, red)"), Some(Color::rgb(0, 0, 255)));
        assert_eq!(
            parse("light-dark(rgb(1, 2, 3), rgb(4, 5, 6))"),
            Some(Color::rgb(1, 2, 3))
        );
        assert_eq!(parse("light-dark(#ff0000)"), None);
        assert_eq!(parse("light-dark(bogus, red)"), None);
    }
}
