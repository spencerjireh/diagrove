//! Line break opportunities (UAX #14, as Chromium's ICU breaker applies it).

use unicode_linebreak::{linebreaks, BreakOpportunity};

/// For every byte offset of `text`, whether a line may break before it. Offset 0 and
/// offsets inside a character are never opportunities. Mandatory breaks reported by
/// the algorithm are treated as ordinary opportunities: forced breaks are items of
/// their own in the inline layout.
pub(crate) fn opportunities(text: &str) -> Vec<bool> {
    let mut out = vec![false; text.len() + 1];
    let bytes = text.as_bytes();
    for (offset, kind) in linebreaks(text) {
        if offset > 0 && offset < text.len() {
            out[offset] = matches!(
                kind,
                BreakOpportunity::Allowed | BreakOpportunity::Mandatory
            );
        }
    }
    // Between two printable ASCII characters Chromium does not ask ICU: it has a
    // table of its own, which for instance keeps a URL in one piece up to a `?`.
    for i in 1..bytes.len() {
        let (a, b) = (bytes[i - 1], bytes[i]);
        if (33..=126).contains(&a) && (33..=126).contains(&b) {
            out[i] = ascii_break(a, b);
        }
    }
    out
}

/// Whether Chromium allows a line break between the printable ASCII characters `a`
/// and `b`. Measured for all pairs in the reference browser.
fn ascii_break(a: u8, b: u8) -> bool {
    match a {
        b'-' => !(b.is_ascii_digit() || b"!$),./:;?]}".contains(&b)),
        b'?' => !b"!\"'),./:;?]}".contains(&b),
        b'!' | b'"' | b'#' | b'%' | b'&' | b')' | b'*' | b'+' | b',' | b'.' | b':' | b';'
        | b'=' | b'>' | b'\\' | b']' | b'|' | b'}' | b'~' => b"(<[{".contains(&b),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn breaks(text: &str) -> Vec<usize> {
        opportunities(text)
            .iter()
            .enumerate()
            .filter_map(|(i, b)| b.then_some(i))
            .collect()
    }

    #[test]
    fn spaces_and_hyphens() {
        assert_eq!(breaks("ab cd"), vec![3]);
        assert_eq!(breaks("ab  cd"), vec![4]);
        assert_eq!(breaks("well-known"), vec![5]);
        assert_eq!(breaks("a\u{a0}b"), Vec::<usize>::new());
        assert_eq!(breaks("http://example.com/a/b?x=1"), vec![23]);
        assert_eq!(breaks("f(x) a.(b)"), vec![5, 7]);
    }
}
