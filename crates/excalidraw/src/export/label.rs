//! The text of a cell (07, export, "Text"): the label without its markup when the
//! style has `html=1` (06, "Text", step 1), then without control characters and
//! without line breaks at its two ends.

/// The elements whose end is a line break.
const BLOCKS: &[&str] = &["div", "p", "li", "tr", "h1", "h2", "h3", "h4", "h5", "h6"];

/// The elements whose content is removed with them.
const RAW: &[&str] = &["style", "script"];

/// The tags whose removal is not a loss of formatting.
const PLAIN: &[&str] = &["br", "div", "p"];

/// The references that are decoded, with their character. `&nbsp;` is a space.
const NAMED: &[(&str, char)] = &[
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("apos", '\''),
    ("nbsp", ' '),
];

/// The text of a label, and whether a tag other than `br`, `div` and `p` was removed
/// to find it.
pub(super) fn text(label: &str, html: bool) -> (String, bool) {
    if html {
        let (stripped, formatting) = strip(label);
        (clean(&decode(&stripped)), formatting)
    } else {
        (clean(label), false)
    }
}

/// A tag (or comment) that starts at a `<`.
struct Tag<'a> {
    /// The name as written; empty for a comment, a declaration or an instruction.
    name: &'a str,
    closing: bool,
    /// Where it ends: after its `>`, or the end of the label when it has none.
    end: usize,
}

fn tag_at(label: &str, at: usize) -> Option<Tag<'_>> {
    let b = label.as_bytes();
    let rest = &label[at..];
    if let Some(comment) = rest.strip_prefix("<!--") {
        let end = comment.find("-->").map_or(b.len(), |n| at + 4 + n + 3);
        return Some(Tag {
            name: "",
            closing: false,
            end,
        });
    }
    if rest.starts_with("<!") || rest.starts_with("<?") {
        let end = rest.find('>').map_or(b.len(), |n| at + n + 1);
        return Some(Tag {
            name: "",
            closing: false,
            end,
        });
    }
    let closing = b.get(at + 1) == Some(&b'/');
    let from = at + 1 + usize::from(closing);
    if !b.get(from).is_some_and(u8::is_ascii_alphabetic) {
        return None;
    }
    let mut q = from;
    while b.get(q).is_some_and(u8::is_ascii_alphanumeric) {
        q += 1;
    }
    let name = &label[from..q];
    // To the `>` that is not inside a quoted attribute value.
    let mut quote = 0u8;
    while q < b.len() {
        let c = b[q];
        if quote != 0 {
            if c == quote {
                quote = 0;
            }
        } else if c == b'>' {
            return Some(Tag {
                name,
                closing,
                end: q + 1,
            });
        } else if !closing && (c == b'"' || c == b'\'') {
            quote = c;
        }
        q += 1;
    }
    Some(Tag {
        name,
        closing,
        end: b.len(),
    })
}

fn is(name: &str, among: &[&str]) -> bool {
    among.iter().any(|n| name.eq_ignore_ascii_case(n))
}

/// The label without its tags: a `<br>` and the end of a block element are line
/// breaks, `style` and `script` elements go with their content. Also whether a tag
/// other than `br`, `div` and `p` was among them.
fn strip(label: &str) -> (String, bool) {
    let b = label.as_bytes();
    let mut out = String::with_capacity(label.len());
    let mut formatting = false;
    let (mut at, mut copied) = (0, 0);
    while at < b.len() {
        if b[at] != b'<' {
            at += 1;
            continue;
        }
        let Some(tag) = tag_at(label, at) else {
            at += 1;
            continue;
        };
        out.push_str(&label[copied..at]);
        if !is(tag.name, PLAIN) {
            formatting = true;
        }
        let mut end = tag.end;
        if is(tag.name, &["br"]) || (tag.closing && is(tag.name, BLOCKS)) {
            out.push('\n');
        } else if !tag.closing && is(tag.name, RAW) {
            // Up to and with the element's end tag; all the rest without one.
            end = b.len();
            let mut q = tag.end;
            while let Some(n) = label[q..].find("</") {
                let close = q + n;
                match tag_at(label, close) {
                    Some(t) if t.name.eq_ignore_ascii_case(tag.name) => {
                        end = t.end;
                        break;
                    }
                    _ => q = close + 2,
                }
            }
        }
        at = end;
        copied = end;
    }
    out.push_str(&label[copied..]);
    (out, formatting)
}

/// The character a reference at `at` (an `&`) stands for, and where it ends.
fn reference(text: &str, at: usize) -> Option<(char, usize)> {
    let rest = &text[at + 1..];
    let semi = rest.find(';')?;
    let body = &rest[..semi];
    let end = at + 1 + semi + 1;
    if let Some(number) = body.strip_prefix('#') {
        let (digits, radix) = match number.strip_prefix(['x', 'X']) {
            Some(hex) => (hex, 16),
            None => (number, 10),
        };
        if digits.is_empty() || !digits.bytes().all(|c| (c as char).is_digit(radix)) {
            return None;
        }
        let code = u32::from_str_radix(digits, radix).ok()?;
        return char::from_u32(code).map(|c| (c, end));
    }
    NAMED
        .iter()
        .find(|(name, _)| *name == body)
        .map(|&(_, c)| (c, end))
}

/// `text` with its references decoded, each once; any other `&` stays.
fn decode(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut from = 0;
    while let Some(n) = text[from..].find('&') {
        let at = from + n;
        match reference(text, at) {
            Some((c, end)) => {
                out.push_str(&text[copied..at]);
                out.push(c);
                copied = end;
                from = end;
            }
            None => from = at + 1,
        }
    }
    out.push_str(&text[copied..]);
    out
}

/// Without control characters other than the line break (a tab is a space) and
/// without the line breaks at the two ends. The control characters are those of 07:
/// U+0000 to U+001F and U+007F to U+009F.
fn clean(text: &str) -> String {
    let kept: String = text
        .chars()
        .filter_map(|c| match c {
            '\t' => Some(' '),
            '\n' => Some('\n'),
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect();
    kept.trim_matches('\n').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_labels_are_taken_as_they_are() {
        assert_eq!(
            text("a <b>b</b> &amp; c", false),
            ("a <b>b</b> &amp; c".to_owned(), false)
        );
        assert_eq!(
            text("\n\na\tb\r\nc\u{1}\u{7f}\u{85}d\n", false).0,
            "a b\ncd"
        );
        assert_eq!(text("  two  spaces  ", false).0, "  two  spaces  ");
    }

    #[test]
    fn html_labels_lose_their_tags() {
        assert_eq!(
            text("a<br>b<br/>c<BR />d", true),
            ("a\nb\nc\nd".to_owned(), false)
        );
        assert_eq!(
            text("<div>a</div><p>b</p>", true),
            ("a\nb".to_owned(), false)
        );
        assert_eq!(text("<b>a</b>", true), ("a".to_owned(), true));
        assert_eq!(
            text("<ul><li>a</li><li>b</li></ul>", true),
            ("a\nb".to_owned(), true)
        );
        assert_eq!(
            text("x<style>p{color:red}</style>y<script>1<2</script>z", true),
            ("xyz".to_owned(), true)
        );
        assert_eq!(text("a<!-- note -->b", true), ("ab".to_owned(), true));
        assert_eq!(text("a < b", true), ("a < b".to_owned(), false));
        assert_eq!(
            text("<span title=\"a>b\">c</span>", true),
            ("c".to_owned(), true)
        );
    }

    #[test]
    fn references_are_decoded_once() {
        assert_eq!(
            text(
                "&amp;&lt;&gt;&quot;&apos;&nbsp;&#65;&#x42;&copy;&amp;amp;",
                true
            )
            .0,
            "&<>\"' AB&copy;&amp;"
        );
        assert_eq!(text("&lt;b&gt;", true), ("<b>".to_owned(), false));
        assert_eq!(text("a &#10; b&#9;c", true).0, "a \n b c");
    }
}
