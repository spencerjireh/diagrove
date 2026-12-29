//! Numbers as the contract writes them: two decimals, halves away from zero, no
//! trailing zeros, no trailing point, no exponent, `-0` as `0`.
//!
//! An expected number can stand for two texts. Where a value sits within a rounding
//! error of a half (0.005 after a sum or a turn), two correct implementations can
//! land on either side, so the expected text then holds both neighbours and the
//! comparison accepts either. A value that is a half exactly (0.125) has one text.

/// Opens a pair of accepted texts inside an expected text.
pub const ALT: char = '\u{1}';
const SEP: char = '\u{2}';
const END: char = '\u{3}';

/// The digits of `|v|` to two decimals, as an integer count of hundredths in decimal
/// digits, after cutting (not rounding), with what was cut: the third decimal and
/// whether anything follows it.
fn cut(v: f64) -> (Vec<u8>, u8, bool) {
    let text = format!("{:.100}", v.abs());
    let (whole, frac) = text.split_once('.').unwrap_or((&text, ""));
    let frac = frac.as_bytes();
    let mut digits: Vec<u8> = whole.bytes().map(|b| b - b'0').collect();
    digits.push(frac.first().map_or(0, |b| b - b'0'));
    digits.push(frac.get(1).map_or(0, |b| b - b'0'));
    let third = frac.get(2).map_or(0, |b| b - b'0');
    let rest = frac.iter().skip(3).any(|b| *b != b'0');
    (digits, third, rest)
}

fn bump(digits: &mut Vec<u8>) {
    for d in digits.iter_mut().rev() {
        if *d == 9 {
            *d = 0;
        } else {
            *d += 1;
            return;
        }
    }
    digits.insert(0, 1);
}

/// Hundredths as text: `[1, 2, 5, 0]` is `12.5`.
fn write(digits: &[u8], negative: bool) -> String {
    let n = digits.len();
    let mut whole: String = digits[..n - 2].iter().map(|d| (b'0' + d) as char).collect();
    let trimmed = whole.trim_start_matches('0');
    whole = if trimmed.is_empty() {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    };
    let (a, b) = (digits[n - 2], digits[n - 1]);
    let mut out = whole;
    if b != 0 {
        out.push_str(&format!(".{a}{b}"));
    } else if a != 0 {
        out.push_str(&format!(".{a}"));
    }
    if negative && out != "0" {
        out.insert(0, '-');
    }
    out
}

/// The one text of a number, by its exact value.
pub fn round2(v: f64) -> String {
    if !v.is_finite() {
        return "0".to_owned();
    }
    let (mut digits, third, _) = cut(v);
    if third >= 5 {
        bump(&mut digits);
    }
    write(&digits, v < 0.0)
}

/// The text of a number as an expectation. `turned`: the value comes out of a
/// rotation, so even an exact half may be a rounding error away in another
/// implementation.
pub fn expect(v: f64, turned: bool) -> String {
    if !v.is_finite() {
        return "0".to_owned();
    }
    let (digits, third, rest) = cut(v);
    let exact_half = third == 5 && !rest;
    let t = v.abs() * 100.0;
    let near = ((t - t.floor()) - 0.5).abs() < 1e-6;
    let first = round2(v);
    if !near || (exact_half && !turned) {
        return first;
    }
    let low = write(&digits, v < 0.0);
    let mut up = digits;
    bump(&mut up);
    let high = write(&up, v < 0.0);
    let other = if first == low { high } else { low };
    if other == first {
        return first;
    }
    format!("{ALT}{first}{SEP}{other}{END}")
}

/// Every text an expected text stands for.
pub fn variants(expected: &str) -> Vec<String> {
    let Some(at) = expected.find(ALT) else {
        return vec![expected.to_owned()];
    };
    let head = &expected[..at];
    let after = &expected[at + ALT.len_utf8()..];
    let Some(end) = after.find(END) else {
        return vec![expected.to_owned()];
    };
    let (a, b) = after[..end].split_once(SEP).unwrap_or((&after[..end], ""));
    let mut out = Vec::new();
    for tail in variants(&after[end + END.len_utf8()..]) {
        out.push(format!("{head}{a}{tail}"));
        out.push(format!("{head}{b}{tail}"));
    }
    out
}

pub fn matches(expected: &str, actual: &str) -> bool {
    expected == actual || variants(expected).iter().any(|v| v == actual)
}

/// An expected text for a message: `12.34|12.35` where two are accepted.
pub fn show(expected: &str) -> String {
    expected
        .chars()
        .filter_map(|c| match c {
            ALT | END => None,
            SEP => Some('|'),
            c => Some(c),
        })
        .collect()
}

/// A number rounded to `places` decimals, halves away from zero, without trailing
/// zeros, without a trailing point and without an exponent; `-0` is `0`.
pub fn round_to(v: f64, places: usize) -> String {
    if !v.is_finite() {
        return "0".to_owned();
    }
    let text = format!("{:.100}", v.abs());
    let (whole, frac) = text.split_once('.').unwrap_or((&text, ""));
    let mut digits: Vec<u8> = whole
        .bytes()
        .chain(frac.bytes().take(places))
        .map(|b| b - b'0')
        .collect();
    if frac.as_bytes().get(places).is_some_and(|b| *b >= b'5') {
        bump(&mut digits);
    }
    let n = digits.len();
    let text: String = digits.iter().map(|d| (b'0' + d) as char).collect();
    let (whole, frac) = text.split_at(n - places);
    let whole = whole.trim_start_matches('0');
    let whole = if whole.is_empty() { "0" } else { whole };
    let frac = frac.trim_end_matches('0');
    let mut out = if frac.is_empty() {
        whole.to_owned()
    } else {
        format!("{whole}.{frac}")
    };
    if v < 0.0 && out != "0" {
        out.insert(0, '-');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_halves_away_from_zero() {
        for (v, text) in [
            (0.0, "0"),
            (-0.0, "0"),
            (1.0, "1"),
            (2.5, "2.5"),
            (0.125, "0.13"),
            (-0.125, "-0.13"),
            (0.375, "0.38"),
            (2.625, "2.63"),
            (10.456, "10.46"),
            (-0.004, "0"),
            // 1.005 is a little under the half as a double, 99.995 a little over.
            (1.005, "1"),
            (99.995, "100"),
            (99.996, "100"),
            (1e9, "1000000000"),
            (1234.5, "1234.5"),
            (0.1 + 0.2, "0.3"),
            (359.999, "360"),
        ] {
            assert_eq!(round2(v), text, "{v}");
        }
    }

    #[test]
    fn rounds_to_any_number_of_places() {
        for (v, places, text) in [
            (0.0, 6, "0"),
            (std::f64::consts::FRAC_PI_2, 6, "1.570796"),
            (0.00000051, 6, "0.000001"),
            (-0.0000004, 6, "0"),
            (0.125, 2, "0.13"),
            (-2.5, 0, "-3"),
            (1e21, 2, "1000000000000000000000"),
            (12.0, 3, "12"),
        ] {
            assert_eq!(round_to(v, places), text, "{v}");
        }
    }

    #[test]
    fn near_halves_accept_both_sides() {
        assert_eq!(expect(0.125, false), "0.13");
        assert!(matches(&expect(0.125, true), "0.12"));
        assert!(matches(&expect(0.125, true), "0.13"));
        let v = 0.1 + 0.025;
        assert!(matches(&expect(v, false), "0.13"));
        assert!(matches(&expect(0.12499999999999, false), "0.12"));
        assert!(matches(&expect(0.12499999999999, false), "0.13"));
        assert!(!matches(&expect(0.3, false), "0.31"));
        assert!(matches(&format!("8 {}", expect(10.005, false)), "8 10.01"));
        assert_eq!(show(&expect(0.125, true)), "0.13|0.12");
    }
}
