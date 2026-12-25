//! draw.io style strings.
//!
//! A style string is a `;`-separated list of `key=value` pairs and bare tokens
//! (`ellipse;whiteSpace=wrap;html=1;`). [`Style`] keeps every segment exactly as it
//! was written, in order, so that printing an untouched style reproduces the input
//! byte for byte (decision D7). Typed access is layered on top through getters.

use std::fmt;

mod css;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Style {
    /// Raw segments between `;` separators. May contain empty strings (for a trailing
    /// separator, or doubled separators), which are preserved for exact round trips.
    segments: Vec<String>,
}

impl Style {
    pub fn parse(source: &str) -> Self {
        if source.is_empty() {
            return Self::default();
        }
        Self {
            segments: source.split(';').map(str::to_owned).collect(),
        }
    }

    fn split(segment: &str) -> (&str, Option<&str>) {
        match segment.split_once('=') {
            Some((k, v)) => (k, Some(v)),
            None => (segment, None),
        }
    }

    /// Value of `key`. The last occurrence wins, as in draw.io.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.segments
            .iter()
            .rev()
            .find_map(|s| match Self::split(s) {
                (k, Some(v)) if k == key => Some(v),
                _ => None,
            })
    }

    /// Bare tokens (segments without `=`), in order. draw.io treats these as named
    /// stylesheet entries such as `ellipse`, `rhombus`, `text` or `edgeLabel`.
    pub fn tokens(&self) -> impl Iterator<Item = &str> {
        self.segments
            .iter()
            .filter(|s| !s.is_empty() && !s.contains('='))
            .map(String::as_str)
    }

    pub fn has_token(&self, token: &str) -> bool {
        self.tokens().any(|t| t == token)
    }

    /// All `key=value` pairs in order of appearance.
    pub fn pairs(&self) -> impl Iterator<Item = (&str, &str)> {
        self.segments.iter().filter_map(|s| s.split_once('='))
    }

    pub fn f64(&self, key: &str) -> Option<f64> {
        self.get(key)
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite())
    }

    pub fn f64_or(&self, key: &str, default: f64) -> f64 {
        self.f64(key).unwrap_or(default)
    }

    /// draw.io flags are `1` for true; anything else, including absence, is false
    /// unless a default is given.
    pub fn flag(&self, key: &str, default: bool) -> bool {
        match self.get(key) {
            Some(v) => v.trim() == "1",
            None => default,
        }
    }

    /// A colour-valued key. `None` when the key is absent; `Some(ColorValue::None)`
    /// when it is explicitly `none`.
    pub fn color(&self, key: &str) -> Option<ColorValue> {
        self.get(key).map(ColorValue::parse)
    }

    /// Sets `key` to `value`, replacing the last occurrence or appending.
    pub fn set(&mut self, key: &str, value: &str) {
        let new = format!("{key}={value}");
        if let Some(seg) = self
            .segments
            .iter_mut()
            .rev()
            .find(|s| matches!(Self::split(s), (k, Some(_)) if k == key))
        {
            *seg = new;
            return;
        }
        // Keep a trailing empty segment (the trailing `;`) at the end.
        match self.segments.last() {
            Some(last) if last.is_empty() => {
                let at = self.segments.len() - 1;
                self.segments.insert(at, new);
            }
            _ => self.segments.push(new),
        }
    }
}

impl Style {
    /// Adds the bare token `token` (for example `ellipse`) unless it is present,
    /// dropping any `token=value` pair of the same name.
    pub fn set_token(&mut self, token: &str) {
        self.segments
            .retain(|s| !matches!(Self::split(s), (k, Some(_)) if k == token));
        if self.has_token(token) {
            return;
        }
        match self.segments.last() {
            Some(last) if last.is_empty() => {
                let at = self.segments.len() - 1;
                self.segments.insert(at, token.to_owned());
            }
            _ => self.segments.push(token.to_owned()),
        }
    }

    /// Removes every `key=value` pair and every bare token named `key`. Other
    /// segments, including empty ones, are left exactly as written.
    pub fn remove(&mut self, key: &str) {
        self.segments.retain(|s| Self::split(s).0 != key);
        // What is left of `a=1;` once `a` is removed is one empty segment, which
        // is written as the empty string and read back as no segments at all.
        if self.segments.len() == 1 && self.segments[0].is_empty() {
            self.segments.clear();
        }
    }

    /// True when the string has no segments at all.
    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }
}

impl fmt::Display for Style {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.segments.join(";"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const BLACK: Color = Color::rgb(0, 0, 0);
    pub const WHITE: Color = Color::rgb(255, 255, 255);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Multiplies alpha by `opacity` in `0.0..=1.0`.
    pub fn with_opacity(self, opacity: f64) -> Self {
        let a = (f64::from(self.a) * opacity.clamp(0.0, 1.0)).round() as u8;
        Self { a, ..self }
    }

    /// Parses a CSS colour: hexadecimal, `rgb()`, `hsl()`, a named colour or
    /// `light-dark(a, b)` (the light value).
    pub fn parse(s: &str) -> Option<Color> {
        css::parse(s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorValue {
    /// Explicitly no colour (`none`).
    None,
    /// `default`: use the theme default for this property.
    Default,
    Color(Color),
    /// Present but not a colour the browser reads. draw.io passes it to the SVG as
    /// written, where an invalid fill paints black and an invalid stroke nothing;
    /// see [`ColorValue::resolve_fill`] and [`ColorValue::resolve_stroke`].
    Unknown,
}

impl ColorValue {
    pub fn parse(s: &str) -> ColorValue {
        match s.trim() {
            "none" => ColorValue::None,
            // `inherit` takes the colour of the parent cell in draw.io; the default
            // stands in for it.
            "default" | "inherit" => ColorValue::Default,
            other => Color::parse(other).map_or(ColorValue::Unknown, ColorValue::Color),
        }
    }

    /// The fill this value paints: `default` for `default`, black for a value that
    /// is not a colour (the SVG fallback for an invalid fill).
    pub fn resolve_fill(self, default: Option<Color>) -> Option<Color> {
        match self {
            ColorValue::Unknown => Some(Color::BLACK),
            other => other.resolve(default),
        }
    }

    /// The stroke this value paints: `default` for `default`, nothing for a value
    /// that is not a colour (the SVG fallback for an invalid stroke).
    pub fn resolve_stroke(self, default: Option<Color>) -> Option<Color> {
        match self {
            ColorValue::Unknown => None,
            other => other.resolve(default),
        }
    }

    /// Resolves to a concrete colour, using `default` for `Default` and `Unknown`.
    pub fn resolve(self, default: Option<Color>) -> Option<Color> {
        match self {
            ColorValue::None => None,
            ColorValue::Color(c) => Some(c),
            ColorValue::Default | ColorValue::Unknown => default,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn reads_pairs_and_tokens() {
        let s = Style::parse("ellipse;whiteSpace=wrap;html=1;fillColor=#dae8fc;");
        assert_eq!(s.tokens().collect::<Vec<_>>(), vec!["ellipse"]);
        assert_eq!(s.get("whiteSpace"), Some("wrap"));
        assert!(s.flag("html", false));
        assert_eq!(
            s.color("fillColor"),
            Some(ColorValue::Color(Color::rgb(0xda, 0xe8, 0xfc)))
        );
        assert_eq!(s.color("strokeColor"), None);
    }

    #[test]
    fn last_occurrence_wins() {
        let s = Style::parse("rounded=0;rounded=1");
        assert!(s.flag("rounded", false));
    }

    #[test]
    fn set_replaces_or_appends_before_trailing_separator() {
        let mut s = Style::parse("a=1;b=2;");
        s.set("a", "9");
        s.set("c", "3");
        assert_eq!(s.to_string(), "a=9;b=2;c=3;");
    }

    #[test]
    fn removing_the_last_key_leaves_what_the_string_parses_to() {
        let mut s = Style::parse("rounded=0;html=1;");
        s.remove("html");
        s.remove("rounded");
        assert_eq!(s, Style::parse(&s.to_string()));
        assert!(s.is_empty());
        let mut two = Style::parse("a=1;;");
        two.remove("a");
        assert_eq!(two, Style::parse(&two.to_string()));
    }

    #[test]
    fn remove_and_tokens() {
        let mut s = Style::parse("ellipse;a=1;b=2;a=3;");
        s.remove("a");
        assert_eq!(s.to_string(), "ellipse;b=2;");
        s.remove("ellipse");
        assert_eq!(s.to_string(), "b=2;");
        s.set_token("rhombus");
        s.set_token("rhombus");
        assert_eq!(s.to_string(), "b=2;rhombus;");
        s.set_token("b");
        assert_eq!(s.to_string(), "rhombus;b;");
        let mut empty = Style::parse("");
        assert!(empty.is_empty());
        empty.set("x", "1");
        assert_eq!(empty.to_string(), "x=1");
    }

    #[test]
    fn colors() {
        assert_eq!(Color::parse("#fff"), Some(Color::WHITE));
        assert_eq!(
            Color::parse("light-dark(#000000,#ffffff)"),
            Some(Color::BLACK)
        );
        assert_eq!(ColorValue::parse("none"), ColorValue::None);
        assert_eq!(
            ColorValue::parse("bogus").resolve(Some(Color::BLACK)),
            Some(Color::BLACK)
        );
    }

    proptest! {
        #[test]
        fn print_reproduces_any_input(src in "[a-zA-Z0-9=;#., _-]{0,80}") {
            prop_assert_eq!(Style::parse(&src).to_string(), src);
        }
    }
}
