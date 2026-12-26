//! Label text (06, "Structure: flowchart", Text): line breaks and entity codes.

/// Entity names upstream's labels know, with their character.
const NAMED: &[(&str, char)] = &[
    ("quot", '"'),
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("apos", '\''),
    ("nbsp", '\u{a0}'),
    ("copy", '\u{a9}'),
    ("reg", '\u{ae}'),
    ("trade", '\u{2122}'),
    ("deg", '\u{b0}'),
    ("plusmn", '\u{b1}'),
    ("times", '\u{d7}'),
    ("divide", '\u{f7}'),
    ("micro", '\u{b5}'),
    ("para", '\u{b6}'),
    ("sect", '\u{a7}'),
    ("middot", '\u{b7}'),
    ("bull", '\u{2022}'),
    ("hellip", '\u{2026}'),
    ("ndash", '\u{2013}'),
    ("mdash", '\u{2014}'),
    ("lsquo", '\u{2018}'),
    ("rsquo", '\u{2019}'),
    ("ldquo", '\u{201c}'),
    ("rdquo", '\u{201d}'),
    ("laquo", '\u{ab}'),
    ("raquo", '\u{bb}'),
    ("larr", '\u{2190}'),
    ("uarr", '\u{2191}'),
    ("rarr", '\u{2192}'),
    ("darr", '\u{2193}'),
    ("harr", '\u{2194}'),
    ("euro", '\u{20ac}'),
    ("pound", '\u{a3}'),
    ("yen", '\u{a5}'),
    ("cent", '\u{a2}'),
    ("infin", '\u{221e}'),
    ("ne", '\u{2260}'),
    ("le", '\u{2264}'),
    ("ge", '\u{2265}'),
    ("check", '\u{2713}'),
    ("hearts", '\u{2665}'),
    ("semi", ';'),
    ("colon", ':'),
    ("comma", ','),
    ("num", '#'),
    ("lpar", '('),
    ("rpar", ')'),
    ("lbrack", '['),
    ("rbrack", ']'),
    ("lbrace", '{'),
    ("rbrace", '}'),
    ("vert", '|'),
    ("sol", '/'),
    ("bsol", '\\'),
    ("percnt", '%'),
    ("equals", '='),
    ("plus", '+'),
    ("ast", '*'),
    ("excl", '!'),
    ("quest", '?'),
    ("dollar", '$'),
    ("commat", '@'),
    ("lowbar", '_'),
    ("hyphen", '-'),
    ("period", '.'),
    ("grave", '`'),
    ("tilde", '~'),
    ("Hat", '^'),
];

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// Where the entity code that starts at `at` (a `#`) ends: after its `;`.
pub(super) fn entity_end(b: &[u8], at: usize) -> Option<usize> {
    if b.get(at) != Some(&b'#') {
        return None;
    }
    let mut q = at + 1;
    while q < b.len() && is_word(b[q]) {
        q += 1;
    }
    (q > at + 1 && b.get(q) == Some(&b';')).then_some(q + 1)
}

/// The length of a `<br>`, `<br/>` or `<br />` at `at`.
fn br_len(b: &[u8], at: usize) -> Option<usize> {
    if b.get(at) != Some(&b'<')
        || !b.get(at + 1).is_some_and(|c| c.eq_ignore_ascii_case(&b'b'))
        || !b.get(at + 2).is_some_and(|c| c.eq_ignore_ascii_case(&b'r'))
    {
        return None;
    }
    let mut q = at + 3;
    while b.get(q).is_some_and(|c| c.is_ascii_whitespace()) {
        q += 1;
    }
    if b.get(q) == Some(&b'/') {
        q += 1;
    }
    (b.get(q) == Some(&b'>')).then_some(q + 1 - at)
}

/// A label as it is shown: `<br>` forms are line breaks, entity codes their
/// characters; a code that names nothing stays as written.
pub(crate) fn decode(raw: &str) -> String {
    let b = raw.as_bytes();
    if !b.iter().any(|&c| c == b'<' || c == b'#') {
        return raw.to_owned();
    }
    let mut out = String::with_capacity(raw.len());
    let mut at = 0;
    let mut copied = 0;
    while at < b.len() {
        if b[at] == b'<' {
            if let Some(len) = br_len(b, at) {
                out.push_str(&raw[copied..at]);
                out.push('\n');
                at += len;
                copied = at;
                continue;
            }
        } else if b[at] == b'#' {
            if let Some(end) = entity_end(b, at) {
                let name = &raw[at + 1..end - 1];
                let found = if name.bytes().all(|c| c.is_ascii_digit()) {
                    name.parse::<u32>().ok().and_then(char::from_u32)
                } else {
                    NAMED.iter().find(|(n, _)| *n == name).map(|&(_, c)| c)
                };
                if let Some(c) = found {
                    out.push_str(&raw[copied..at]);
                    out.push(c);
                    at = end;
                    copied = at;
                    continue;
                }
            }
        }
        at += 1;
    }
    out.push_str(&raw[copied..]);
    out
}

/// `text` without the quotes around it, if it has both.
pub(crate) fn unquote(text: &str) -> &str {
    if text.len() >= 2 && text.starts_with('"') && text.ends_with('"') {
        &text[1..text.len() - 1]
    } else {
        text
    }
}

/// Whether the text asks for an icon (`fa:fa-name`, `fab:fa-name`, ...).
pub(super) fn has_icon(text: &str) -> bool {
    let b = text.as_bytes();
    let mut from = 0;
    while let Some(found) = text[from..].find(":fa-") {
        let at = from + found;
        let head = &b[..at];
        let family = if head.ends_with(b"fa") {
            2
        } else if head.len() >= 3
            && head[head.len() - 3..head.len() - 1] == *b"fa"
            && b"bklrs".contains(&head[head.len() - 1])
        {
            3
        } else {
            0
        };
        if family > 0 && (head.len() == family || !is_word(head[head.len() - family - 1])) {
            return true;
        }
        from = at + 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breaks_and_entities() {
        assert_eq!(decode("a<br>b<br/>c<BR />d"), "a\nb\nc\nd");
        assert_eq!(
            decode("#35;1 #quot;x#quot; #amp; #nope; #9731;"),
            "#1 \"x\" & #nope; \u{2603}"
        );
        assert_eq!(decode("<b>bold</b> # 5; <brx>"), "<b>bold</b> # 5; <brx>");
        assert_eq!(unquote("\"a\""), "a");
        assert_eq!(unquote("\""), "\"");
    }

    #[test]
    fn icons() {
        assert!(has_icon("fa:fa-car Car"));
        assert!(has_icon("a fab:fa-github"));
        assert!(!has_icon("alfa:fa-x"));
        assert!(!has_icon("sofa: fa-x"));
    }
}
