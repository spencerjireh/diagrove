//! The text of an element and how it is written (06, fourth round, "Text").

/// The elements whose end is a line break.
const BLOCKS: &[&str] = &["div", "p", "li", "tr", "h1", "h2", "h3", "h4", "h5", "h6"];

/// The elements whose content is removed with them.
const RAW: &[&str] = &["style", "script"];

/// The references that are decoded, with their character. `&nbsp;` is a space.
const NAMED: &[(&str, char)] = &[
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("apos", '\''),
    ("nbsp", ' '),
];

/// The text of a label: the markup taken out when `html`, then cleaned.
pub(super) fn text(label: &str, html: bool) -> String {
    if html {
        clean(&decode(&strip(label)))
    } else {
        clean(label)
    }
}

/// A tag (or comment) that starts at a `<`.
struct Tag<'a> {
    /// Lower-case name; empty for a comment, a declaration or an instruction.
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
/// breaks, `style` and `script` elements go with their content.
fn strip(label: &str) -> String {
    let b = label.as_bytes();
    let mut out = String::with_capacity(label.len());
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
    out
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

/// The control characters that are removed: U+0000 to U+001F and U+007F. The line
/// feed and the tab are dealt with before.
fn is_control(c: char) -> bool {
    c < ' ' || c == '\u{7f}'
}

/// Without control characters (a tab is a space), each line without the spaces at
/// its ends and with single spaces inside, and without empty lines.
fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split('\n') {
        let mut started = false;
        let mut gap = false;
        for c in line.chars() {
            let c = if c == '\t' { ' ' } else { c };
            if c == ' ' {
                gap = true;
            } else if !is_control(c) {
                if !started {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    started = true;
                } else if gap {
                    out.push(' ');
                }
                gap = false;
                out.push(c);
            }
        }
    }
    out
}

/// A text as it is written: between double quotes, with the characters Mermaid
/// reads as syntax as entity codes and a line break as `<br/>`.
pub(super) fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '#' => out.push_str("#35;"),
            '"' => out.push_str("#34;"),
            '<' => out.push_str("#60;"),
            '>' => out.push_str("#62;"),
            '|' => out.push_str("#124;"),
            '&' => out.push_str("#38;"),
            '`' => out.push_str("#96;"),
            '\n' => out.push_str("<br/>"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_labels_keep_their_markup() {
        assert_eq!(
            text("<b>a</b> &amp; b<br>c", false),
            "<b>a</b> &amp; b<br>c"
        );
    }

    #[test]
    fn breaks_and_block_ends_are_line_breaks() {
        assert_eq!(text("a<br>b<br/>c<br />d<BR>e", true), "a\nb\nc\nd\ne");
        assert_eq!(text("a</br>b", true), "a\nb");
        for tag in BLOCKS {
            let label = format!("<{tag}>a</{tag}>b");
            assert_eq!(text(&label, true), "a\nb", "{tag}");
            let upper = format!("<{0}>a</{0}>b", tag.to_uppercase());
            assert_eq!(text(&upper, true), "a\nb", "{tag}");
        }
        // The start of a block element is no break, and neither is another element.
        assert_eq!(text("a<div>b</div>", true), "ab");
        assert_eq!(text("a<span>b</span>c<td>d</td>e", true), "abcde");
        assert_eq!(text("<ul><li>one</li><li>two</li></ul>", true), "one\ntwo");
    }

    #[test]
    fn other_tags_are_removed() {
        assert_eq!(
            text("<b>bold</b> <i class=\"x\">it</i><img src='a>b'/>!", true),
            "bold it!"
        );
        assert_eq!(text("a<!-- <b> > -->b<!DOCTYPE html>c<?x?>d", true), "abcd");
        assert_eq!(text("<font color=\"#f00\">red</font>", true), "red");
        // What is not a tag stays.
        assert_eq!(text("a < b > c <3 </ 4 <>", true), "a < b > c <3 </ 4 <>");
        // A tag that is not closed takes the rest.
        assert_eq!(text("a<b", true), "a");
        assert_eq!(text("a<!-- b", true), "a");
    }

    #[test]
    fn style_and_script_go_with_their_content() {
        assert_eq!(text("a<style>p { x: y }</style>b", true), "ab");
        assert_eq!(
            text("a<SCRIPT type=\"x\">if (a </b) {}</Script >b", true),
            "ab"
        );
        assert_eq!(text("a<style>p</styles>q</style>b", true), "ab");
        assert_eq!(text("a<script>b", true), "a");
        assert_eq!(text("a</style>b", true), "ab");
    }

    #[test]
    fn references_are_decoded_once_after_the_tags() {
        assert_eq!(text("&amp;&lt;&gt;&quot;&apos;a&nbsp;b", true), "&<>\"'a b");
        assert_eq!(text("&#65;&#x42;&#X63;&#x1F600;", true), "ABc\u{1F600}");
        assert_eq!(text("&amp;lt; &lt;b&gt;", true), "&lt; <b>");
        assert_eq!(text("&am<b></b>p;", true), "&");
        // Anything else stays as written.
        assert_eq!(
            text("&copy; &AMP; &amp &#; &#x; &#xZ; &#1a; & ;", true),
            "&copy; &AMP; &amp &#; &#x; &#xZ; &#1a; & ;"
        );
        assert_eq!(
            text("&#xD800;&#x110000;&#99999999999;", true),
            "&#xD800;&#x110000;&#99999999999;"
        );
        // A decoded control character goes; a decoded line break is one.
        assert_eq!(text("a&#7;b&#9;c&#10;d", true), "ab c\nd");
        assert_eq!(text("a&nbsp;&nbsp; b&nbsp;", true), "a b");
    }

    #[test]
    fn cleaning() {
        assert_eq!(text("  a \t  b  ", false), "a b");
        assert_eq!(text("a\r\n\n  \n b \n", false), "a\nb");
        assert_eq!(text("a\u{0}b\u{7f}c\u{1f}d\u{1b}", false), "abcd");
        // U+0080 to U+009F stay.
        assert_eq!(text("a\u{85}b\u{9f}", false), "a\u{85}b\u{9f}");
        assert_eq!(text(" \t\n \u{1} ", false), "");
        assert_eq!(text("", false), "");
        // Only the space and the tab are spaces.
        assert_eq!(text("\u{a0}a\u{3000}", false), "\u{a0}a\u{3000}");
        assert_eq!(text("a \u{1} b", false), "a b");
    }

    #[test]
    fn quoting() {
        assert_eq!(quoted("Start"), "\"Start\"");
        assert_eq!(
            quoted("#\"<>|&`\n"),
            "\"#35;#34;#60;#62;#124;#38;#96;<br/>\""
        );
        assert_eq!(
            quoted("a [b] (c) {d} / \\ ; : % ' é"),
            "\"a [b] (c) {d} / \\ ; : % ' é\""
        );
    }
}
