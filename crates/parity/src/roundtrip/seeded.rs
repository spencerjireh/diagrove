//! Seeded losses for the round-trip harness (docs/specs/12-evals.md, "Seeded
//! losses"): deliberately lossy converters, each making one kind of careless change
//! to a file, and tolerated rewrites that change only spelling. The harness must
//! flag every loss and pass every tolerated rewrite; `tests/roundtrip_seeded.rs`
//! holds it to that.
//!
//! The transformations edit the file's text in place, so everything they do not
//! touch stays byte for byte as it was. They are test equipment, not an exporter.

use std::io::Write as _;
use std::ops::Range;

use base64::Engine as _;

use super::xml::{decode_payload, known_attributes, VOCABULARY};

#[derive(Clone, Debug)]
struct Attr {
    name: String,
    /// The whole attribute with the whitespace before it.
    span: Range<usize>,
    /// The raw value between the quotes.
    value: Range<usize>,
}

#[derive(Clone, Debug)]
struct Tag {
    span: Range<usize>,
    name: String,
    closing: bool,
    self_closing: bool,
    attrs: Vec<Attr>,
}

#[derive(Clone, Debug)]
enum Token {
    Tag(Tag),
    Comment(Range<usize>),
    Instruction(Range<usize>),
}

/// Splits XML text into tags, comments and processing instructions, with byte
/// ranges into the text. CDATA sections and text are skipped.
fn tokens(text: &str) -> Vec<Token> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(offset) = text[i..].find('<') {
        let start = i + offset;
        let rest = &text[start..];
        if rest.starts_with("<!--") {
            let end = rest.find("-->").map_or(text.len(), |e| start + e + 3);
            out.push(Token::Comment(start..end));
            i = end;
        } else if rest.starts_with("<![CDATA[") {
            i = rest.find("]]>").map_or(text.len(), |e| start + e + 3);
        } else if rest.starts_with("<?") {
            let end = rest.find("?>").map_or(text.len(), |e| start + e + 2);
            out.push(Token::Instruction(start..end));
            i = end;
        } else if rest.starts_with("<!") {
            i = rest.find('>').map_or(text.len(), |e| start + e + 1);
        } else {
            let closing = rest.starts_with("</");
            let name_start = start + if closing { 2 } else { 1 };
            let mut p = name_start;
            while p < bytes.len() && !matches!(bytes[p], b' ' | b'\t' | b'\n' | b'\r' | b'/' | b'>')
            {
                p += 1;
            }
            let name = text[name_start..p].to_owned();
            let mut attrs = Vec::new();
            let mut self_closing = false;
            loop {
                let before = p;
                while p < bytes.len() && matches!(bytes[p], b' ' | b'\t' | b'\n' | b'\r') {
                    p += 1;
                }
                if p >= bytes.len() {
                    break;
                }
                if bytes[p] == b'>' {
                    p += 1;
                    break;
                }
                if bytes[p] == b'/' {
                    self_closing = true;
                    p += 1;
                    continue;
                }
                let attr_name_start = p;
                while p < bytes.len()
                    && !matches!(bytes[p], b'=' | b' ' | b'\t' | b'\n' | b'\r' | b'>')
                {
                    p += 1;
                }
                let attr_name = text[attr_name_start..p].to_owned();
                while p < bytes.len() && bytes[p] != b'"' && bytes[p] != b'\'' && bytes[p] != b'>' {
                    p += 1;
                }
                if p >= bytes.len() || bytes[p] == b'>' {
                    continue;
                }
                let quote = bytes[p];
                let value_start = p + 1;
                p = value_start;
                while p < bytes.len() && bytes[p] != quote {
                    p += 1;
                }
                attrs.push(Attr {
                    name: attr_name,
                    span: before..(p + 1).min(bytes.len()),
                    value: value_start..p,
                });
                p = (p + 1).min(bytes.len());
            }
            out.push(Token::Tag(Tag {
                span: start..p,
                name,
                closing,
                self_closing,
                attrs,
            }));
            i = p;
        }
        if i >= text.len() {
            break;
        }
    }
    out
}

fn tags(text: &str) -> Vec<Tag> {
    tokens(text)
        .into_iter()
        .filter_map(|t| match t {
            Token::Tag(tag) => Some(tag),
            _ => None,
        })
        .collect()
}

/// The byte range of the element that starts at `tags[index]`.
fn extent(tags: &[Tag], index: usize) -> Range<usize> {
    let start = &tags[index];
    if start.self_closing {
        return start.span.clone();
    }
    let mut depth = 0usize;
    for tag in &tags[index..] {
        if tag.self_closing {
            continue;
        }
        if tag.closing {
            depth -= 1;
            if depth == 0 {
                return start.span.start..tag.span.end;
            }
        } else {
            depth += 1;
        }
    }
    start.span.start..tags.last().map_or(start.span.end, |t| t.span.end)
}

fn splice(text: &str, range: Range<usize>, with: &str) -> String {
    format!("{}{with}{}", &text[..range.start], &text[range.end..])
}

fn unescape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';') else { break };
        let entity = &rest[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
                .map(|h| u32::from_str_radix(h, 16))
                .or_else(|| entity.strip_prefix('#').map(str::parse))
                .and_then(Result::ok)
                .and_then(char::from_u32),
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\n' => out.push_str("&#xa;"),
            '\r' => out.push_str("&#xd;"),
            '\t' => out.push_str("&#x9;"),
            c => out.push(c),
        }
    }
    out
}

/// The set `encodeURIComponent` leaves alone is letters, digits and `-_.!~*'()`.
const COMPONENT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

/// Encodes a page the way draw.io does: percent-encode, raw deflate, base64.
pub fn encode_payload(xml: &str, level: u32) -> String {
    let encoded = percent_encoding::utf8_percent_encode(xml, COMPONENT).to_string();
    let mut deflater =
        flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::new(level));
    deflater
        .write_all(encoded.as_bytes())
        .expect("writing to a Vec cannot fail");
    let bytes = deflater.finish().expect("writing to a Vec cannot fail");
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// The content ranges of `diagram` elements: (range, is a compressed payload).
fn page_contents(text: &str) -> Vec<(Range<usize>, bool)> {
    let tags = tags(text);
    let mut out = Vec::new();
    for (i, tag) in tags.iter().enumerate() {
        if tag.name != "diagram" || tag.closing || tag.self_closing {
            continue;
        }
        let whole = extent(&tags, i);
        let Some(close) = text[..whole.end].rfind("</") else {
            continue;
        };
        let content = tag.span.end..close;
        let body = &text[content.clone()];
        let compressed = !body.contains('<') && !body.trim().is_empty();
        out.push((content, compressed));
    }
    out
}

/// Applies `edit` to the file's own text, and if that changes nothing, to the first
/// compressed page it does change, re-encoding the page.
fn in_any_page(text: &str, edit: fn(&str) -> Option<String>) -> Option<String> {
    if let Some(changed) = edit(text).filter(|c| c != text) {
        return Some(changed);
    }
    for (range, compressed) in page_contents(text) {
        if !compressed {
            continue;
        }
        let Ok(inner) = decode_payload(&text[range.clone()]) else {
            continue;
        };
        if let Some(changed) = edit(&inner).filter(|c| *c != inner) {
            return Some(splice(text, range, &encode_payload(&changed, 9)));
        }
    }
    None
}

fn is_wrapper(name: &str) -> bool {
    matches!(name, "UserObject" | "object")
}

fn drop_unknown_attribute(text: &str) -> Option<String> {
    for tag in tags(text) {
        if tag.closing || is_wrapper(&tag.name) || !VOCABULARY.contains(&tag.name.as_str()) {
            continue;
        }
        let known = known_attributes(&tag.name);
        if let Some(attr) = tag
            .attrs
            .iter()
            .find(|a| !known.contains(&a.name.as_str()) && !a.name.starts_with("xmlns"))
        {
            return Some(splice(text, attr.span.clone(), ""));
        }
    }
    None
}

fn drop_wrapper_property(text: &str) -> Option<String> {
    const BUILT_IN: &[&str] = &["label", "id", "placeholders", "link", "tooltip", "tags"];
    for tag in tags(text) {
        if tag.closing || !is_wrapper(&tag.name) {
            continue;
        }
        if let Some(attr) = tag
            .attrs
            .iter()
            .find(|a| !BUILT_IN.contains(&a.name.as_str()))
        {
            return Some(splice(text, attr.span.clone(), ""));
        }
    }
    None
}

fn drop_wrapper_link(text: &str) -> Option<String> {
    for tag in tags(text) {
        if tag.closing || !is_wrapper(&tag.name) {
            continue;
        }
        if let Some(attr) = tag
            .attrs
            .iter()
            .find(|a| matches!(a.name.as_str(), "link" | "tooltip"))
        {
            return Some(splice(text, attr.span.clone(), ""));
        }
    }
    None
}

/// Direct child elements of the first `root` element, as byte ranges.
fn root_children(text: &str) -> Vec<Range<usize>> {
    let tags = tags(text);
    let Some(root) = tags.iter().position(|t| t.name == "root" && !t.closing) else {
        return Vec::new();
    };
    let end = extent(&tags, root).end;
    let mut out = Vec::new();
    let mut i = root + 1;
    while i < tags.len() && tags[i].span.start < end {
        if tags[i].closing {
            break;
        }
        let range = extent(&tags, i);
        while i < tags.len() && tags[i].span.start < range.end {
            i += 1;
        }
        out.push(range);
    }
    out
}

fn reorder_cells(text: &str) -> Option<String> {
    let children = root_children(text);
    let [.., a, b] = children.as_slice() else {
        return None;
    };
    Some(format!(
        "{}{}{}{}{}",
        &text[..a.start],
        &text[b.clone()],
        &text[a.end..b.start],
        &text[a.clone()],
        &text[b.end..]
    ))
}

fn drop_last_cell(text: &str) -> Option<String> {
    let children = root_children(text);
    if children.len() <= 2 {
        return None;
    }
    Some(splice(text, children.last()?.clone(), ""))
}

fn value_attrs(text: &str) -> impl Iterator<Item = Attr> {
    tags(text)
        .into_iter()
        .filter(|t| !t.closing)
        .flat_map(|tag| {
            let wanted = if tag.name == "mxCell" {
                "value"
            } else if is_wrapper(&tag.name) {
                "label"
            } else {
                ""
            };
            tag.attrs.into_iter().filter(move |a| a.name == wanted)
        })
}

fn style_attrs(text: &str) -> impl Iterator<Item = Attr> {
    tags(text)
        .into_iter()
        .filter(|t| !t.closing && t.name == "mxCell")
        .flat_map(|tag| tag.attrs.into_iter().filter(|a| a.name == "style"))
}

/// Rewrites the first of `attrs` that `edit` changes, working on the unescaped value.
fn rewrite_first(
    text: &str,
    attrs: impl Iterator<Item = Attr>,
    edit: impl Fn(&str) -> String,
) -> Option<String> {
    for attr in attrs {
        let value = unescape(&text[attr.value.clone()]);
        let edited = edit(&value);
        if edited != value {
            return Some(splice(text, attr.value, &escape(&edited)));
        }
    }
    None
}

fn trim_value(text: &str) -> Option<String> {
    rewrite_first(text, value_attrs(text), |v| v.trim().to_owned())
}

fn collapse_value_whitespace(text: &str) -> Option<String> {
    rewrite_first(text, value_attrs(text), |v| {
        let mut out = String::new();
        let mut last_space = false;
        for c in v.chars() {
            let space = c == ' ';
            if !(space && last_space) {
                out.push(c);
            }
            last_space = space;
        }
        out
    })
}

fn truncate_long_value(text: &str) -> Option<String> {
    rewrite_first(text, value_attrs(text), |v| v.chars().take(4096).collect())
}

fn sanitise_html(text: &str) -> Option<String> {
    rewrite_first(text, value_attrs(text), |v| {
        match (v.find("<script"), v.find("</script>")) {
            (Some(a), Some(b)) if a < b => format!("{}{}", &v[..a], &v[b + 9..]),
            _ => v
                .replace(" onclick=\"x()\"", "")
                .replace(" onerror=\"alert(2)\"", ""),
        }
    })
}

fn tidy_html(text: &str) -> Option<String> {
    rewrite_first(text, value_attrs(text), |v| {
        v.replace("<br/>", "<br>")
            .replace("<br />", "<br>")
            .replace("<BR>", "<br>")
    })
}

/// A value's newline written as a literal line break, which XML reads as a space.
fn newline_written_literally(text: &str) -> Option<String> {
    for tag in tags(text) {
        for attr in &tag.attrs {
            let raw = &text[attr.value.clone()];
            for reference in ["&#xa;", "&#xA;", "&#10;"] {
                if raw.contains(reference) {
                    return Some(splice(
                        text,
                        attr.value.clone(),
                        &raw.replacen(reference, "\n", 1),
                    ));
                }
            }
        }
    }
    None
}

fn double_escape(text: &str) -> Option<String> {
    for attr in value_attrs(text) {
        let raw = &text[attr.value.clone()];
        if raw.contains("&lt;") {
            return Some(splice(
                text,
                attr.value,
                &raw.replacen("&lt;", "&amp;lt;", 1),
            ));
        }
    }
    None
}

fn unescape_once(text: &str) -> Option<String> {
    for attr in value_attrs(text) {
        let raw = &text[attr.value.clone()];
        if raw.contains("&amp;amp;") {
            return Some(splice(
                text,
                attr.value,
                &raw.replacen("&amp;amp;", "&amp;", 1),
            ));
        }
    }
    None
}

fn drop_empty_value(text: &str) -> Option<String> {
    for tag in tags(text) {
        if tag.closing || tag.name != "mxCell" {
            continue;
        }
        if let Some(attr) = tag
            .attrs
            .iter()
            .find(|a| matches!(a.name.as_str(), "value" | "style") && a.value.is_empty())
        {
            return Some(splice(text, attr.span.clone(), ""));
        }
    }
    None
}

fn normalise_style(text: &str) -> Option<String> {
    rewrite_first(text, style_attrs(text), |style| {
        let mut entries: Vec<(String, Option<String>)> = Vec::new();
        for segment in style.split(';') {
            let segment = segment.trim();
            if segment.is_empty() {
                continue;
            }
            let (key, value) = match segment.split_once('=') {
                Some((k, v)) => (k.trim().to_owned(), Some(v.trim().to_owned())),
                None => (segment.to_owned(), None),
            };
            match entries.iter_mut().find(|(k, _)| *k == key) {
                Some(entry) => entry.1 = value,
                None => entries.push((key, value)),
            }
        }
        let mut out = String::new();
        for (key, value) in entries {
            out.push_str(&key);
            if let Some(value) = value {
                out.push('=');
                out.push_str(&value);
            }
            out.push(';');
        }
        out
    })
}

fn sort_style_keys(text: &str) -> Option<String> {
    rewrite_first(text, style_attrs(text), |style| {
        let trailing = style.ends_with(';');
        let mut segments: Vec<&str> = style
            .strip_suffix(';')
            .unwrap_or(style)
            .split(';')
            .collect();
        segments.sort_unstable();
        let mut out = segments.join(";");
        if trailing {
            out.push(';');
        }
        out
    })
}

fn drop_unknown_style_key(text: &str) -> Option<String> {
    rewrite_first(text, style_attrs(text), |style| {
        const UNKNOWN: &[&str] = &[
            "futureKey",
            "vendorHint",
            "x-custom",
            "alpha",
            "diagroveOnly",
            "customKey000",
            "routeHint",
            "note",
            "mystery",
            "someFutureKey",
            "frobLevel",
        ];
        let mut done = false;
        let kept: Vec<&str> = style
            .split(';')
            .filter(|segment| {
                let key = segment.split('=').next().unwrap_or_default().trim();
                if !done && UNKNOWN.contains(&key) {
                    done = true;
                    return false;
                }
                true
            })
            .collect();
        kept.join(";")
    })
}

fn lowercase_colours(text: &str) -> Option<String> {
    rewrite_first(text, style_attrs(text), |style| {
        let mut out = String::with_capacity(style.len());
        let mut hex = 0;
        for c in style.chars() {
            if c == '#' {
                hex = 8;
                out.push(c);
            } else if hex > 0 && c.is_ascii_hexdigit() {
                hex -= 1;
                out.push(c.to_ascii_lowercase());
            } else {
                hex = 0;
                out.push(c);
            }
        }
        out
    })
}

fn renumber_ids(text: &str) -> Option<String> {
    let tags = tags(text);
    let mut ids: Vec<String> = Vec::new();
    for tag in tags.iter().filter(|t| !t.closing) {
        if tag.name == "mxCell" || is_wrapper(&tag.name) {
            if let Some(attr) = tag.attrs.iter().find(|a| a.name == "id") {
                let id = unescape(&text[attr.value.clone()]);
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
    }
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    for tag in tags.iter().filter(|t| !t.closing) {
        if !(tag.name == "mxCell" || is_wrapper(&tag.name)) {
            continue;
        }
        for attr in &tag.attrs {
            if !matches!(attr.name.as_str(), "id" | "parent" | "source" | "target") {
                continue;
            }
            let value = unescape(&text[attr.value.clone()]);
            if let Some(index) = ids.iter().position(|id| *id == value) {
                let renumbered = index.to_string();
                if renumbered != value {
                    edits.push((attr.value.clone(), renumbered));
                }
            }
        }
    }
    if edits.is_empty() {
        return None;
    }
    let mut out = text.to_owned();
    for (range, with) in edits.into_iter().rev() {
        out.replace_range(range, &with);
    }
    Some(out)
}

fn coordinate_attrs(text: &str) -> impl Iterator<Item = Attr> {
    tags(text)
        .into_iter()
        .filter(|t| {
            !t.closing && matches!(t.name.as_str(), "mxGeometry" | "mxPoint" | "mxRectangle")
        })
        .flat_map(|tag| {
            tag.attrs
                .into_iter()
                .filter(|a| matches!(a.name.as_str(), "x" | "y" | "width" | "height"))
        })
}

fn round_coordinate(text: &str) -> Option<String> {
    rewrite_first(text, coordinate_attrs(text), |v| match v.parse::<f64>() {
        Ok(n) if n.is_finite() && n.fract() != 0.0 && n.abs() < 1e15 => format!("{}", n.round()),
        _ => v.to_owned(),
    })
}

fn coordinate_through_f32(text: &str) -> Option<String> {
    rewrite_first(text, coordinate_attrs(text), |v| match v.parse::<f64>() {
        Ok(n) if n.is_finite() && f64::from(n as f32) != n => format!("{}", f64::from(n as f32)),
        _ => v.to_owned(),
    })
}

fn drop_comment_adjacent_element(text: &str) -> Option<String> {
    let tokens = tokens(text);
    let tags = tags(text);
    for (i, token) in tokens.iter().enumerate() {
        if !matches!(token, Token::Comment(_)) {
            continue;
        }
        if let Some(Token::Tag(next)) = tokens.get(i + 1) {
            if !next.closing {
                let index = tags.iter().position(|t| t.span == next.span)?;
                return Some(splice(text, extent(&tags, index), ""));
            }
        }
    }
    None
}

fn drop_comment(text: &str) -> Option<String> {
    tokens(text).into_iter().find_map(|t| match t {
        Token::Comment(range) => Some(splice(text, range, "")),
        _ => None,
    })
}

fn drop_instruction(text: &str) -> Option<String> {
    tokens(text).into_iter().find_map(|t| match t {
        Token::Instruction(range) if !text[range.clone()].starts_with("<?xml ") => {
            Some(splice(text, range, ""))
        }
        _ => None,
    })
}

fn drop_unknown_element(text: &str) -> Option<String> {
    let tags = tags(text);
    let index = tags
        .iter()
        .position(|t| !t.closing && !VOCABULARY.contains(&t.name.as_str()))?;
    Some(splice(text, extent(&tags, index), ""))
}

fn trim_unknown_text(text: &str) -> Option<String> {
    let tags = tags(text);
    for pair in tags.windows(2) {
        let (open, close) = (&pair[0], &pair[1]);
        if open.closing
            || open.self_closing
            || !close.closing
            || close.name != open.name
            || VOCABULARY.contains(&open.name.as_str())
        {
            continue;
        }
        let range = open.span.end..close.span.start;
        let body = &text[range.clone()];
        if body.trim() != body && !body.contains("<![CDATA[") {
            return Some(splice(text, range, body.trim()));
        }
    }
    None
}

fn drop_empty_element(text: &str) -> Option<String> {
    let tags = tags(text);
    for (i, tag) in tags.iter().enumerate() {
        if tag.closing || !matches!(tag.name.as_str(), "mxPoint" | "Array") {
            continue;
        }
        let only_role = tag.attrs.iter().all(|a| a.name == "as");
        let range = extent(&tags, i);
        let empty =
            tag.self_closing || text[tag.span.end..range.end].trim_start().starts_with("</");
        if only_role && empty {
            return Some(splice(text, range, ""));
        }
    }
    None
}

fn write_default_attribute(text: &str) -> Option<String> {
    for tag in tags(text) {
        if tag.closing || tag.name != "mxGeometry" {
            continue;
        }
        if !tag.attrs.iter().any(|a| a.name == "x") {
            let at = tag.span.start + "<mxGeometry".len();
            return Some(splice(text, at..at, " x=\"0\""));
        }
    }
    None
}

fn object_to_user_object(text: &str) -> Option<String> {
    let tags = tags(text);
    let index = tags.iter().position(|t| !t.closing && t.name == "object")?;
    let range = extent(&tags, index);
    let close = text[..range.end].rfind("</object")?;
    let mut out = text.to_owned();
    if !tags[index].self_closing {
        out.replace_range(close..close + "</object".len(), "</UserObject");
    }
    let start = tags[index].span.start;
    out.replace_range(start..start + "<object".len(), "<UserObject");
    Some(out)
}

fn unwrap_wrapper(text: &str) -> Option<String> {
    // Replaces `<UserObject label=".." k=".." id="x"><mxCell ../></UserObject>` by
    // the inner cell with the label as its value and the id moved onto it.
    let tags = tags(text);
    let index = tags
        .iter()
        .position(|t| !t.closing && !t.self_closing && is_wrapper(&t.name))?;
    let wrapper = &tags[index];
    tags.get(index + 1)
        .filter(|t| t.name == "mxCell" && !t.closing)?;
    let range = extent(&tags, index);
    let cell_range = extent(&tags, index + 1);
    let raw = |name: &str| {
        wrapper
            .attrs
            .iter()
            .find(|a| a.name == name)
            .map(|a| &text[a.value.clone()])
    };
    let mut head = String::from("<mxCell");
    if let Some(id) = raw("id") {
        head.push_str(&format!(" id=\"{id}\""));
    }
    if let Some(label) = raw("label") {
        head.push_str(&format!(" value=\"{label}\""));
    }
    let inner = &text[cell_range.clone()];
    let rebuilt = format!("{head}{}", &inner["<mxCell".len()..]);
    Some(splice(text, range, &rebuilt))
}

fn touch_modified(text: &str) -> Option<String> {
    let tag = tags(text).into_iter().find(|t| t.name == "mxfile")?;
    let attr = tag.attrs.iter().find(|a| a.name == "modified")?;
    Some(splice(text, attr.value.clone(), "2027-01-01T00:00:00.000Z"))
}

fn drop_file_attribute(text: &str) -> Option<String> {
    let tag = tags(text).into_iter().find(|t| t.name == "mxfile")?;
    let attr = ["etag", "agent", "host", "version", "type"]
        .iter()
        .find_map(|name| tag.attrs.iter().find(|a| a.name == *name))?;
    Some(splice(text, attr.span.clone(), ""))
}

fn drop_model_attribute(text: &str) -> Option<String> {
    let tag = tags(text).into_iter().find(|t| t.name == "mxGraphModel")?;
    let attr = [
        "background",
        "math",
        "shadow",
        "pageScale",
        "gridSize",
        "dx",
        "grid",
    ]
    .iter()
    .find_map(|name| tag.attrs.iter().find(|a| a.name == *name))?;
    Some(splice(text, attr.span.clone(), ""))
}

fn trim_page_name(text: &str) -> Option<String> {
    for tag in tags(text) {
        if tag.closing || tag.name != "diagram" {
            continue;
        }
        if let Some(attr) = tag.attrs.iter().find(|a| a.name == "name") {
            let raw = &text[attr.value.clone()];
            if raw.trim() != raw {
                return Some(splice(text, attr.value.clone(), raw.trim()));
            }
        }
    }
    None
}

fn reorder_pages(text: &str) -> Option<String> {
    let tags = tags(text);
    let pages: Vec<Range<usize>> = tags
        .iter()
        .enumerate()
        .filter(|(_, t)| t.name == "diagram" && !t.closing)
        .map(|(i, _)| extent(&tags, i))
        .collect();
    let [a, b, ..] = pages.as_slice() else {
        return None;
    };
    Some(format!(
        "{}{}{}{}{}",
        &text[..a.start],
        &text[b.clone()],
        &text[a.end..b.start],
        &text[a.clone()],
        &text[b.end..]
    ))
}

fn drop_last_page(text: &str) -> Option<String> {
    let tags = tags(text);
    let pages: Vec<usize> = tags
        .iter()
        .enumerate()
        .filter(|(_, t)| t.name == "diagram" && !t.closing)
        .map(|(i, _)| i)
        .collect();
    if pages.len() <= 1 {
        return None;
    }
    Some(splice(text, extent(&tags, *pages.last()?), ""))
}

fn compressed_to_plain(text: &str) -> Option<String> {
    let (range, _) = page_contents(text).into_iter().find(|(_, c)| *c)?;
    let inner = decode_payload(&text[range.clone()]).ok()?;
    Some(splice(text, range, &inner))
}

fn plain_to_compressed(text: &str) -> Option<String> {
    let (range, _) = page_contents(text)
        .into_iter()
        .find(|(r, c)| !*c && !text[r.clone()].trim().is_empty())?;
    let payload = encode_payload(text[range.clone()].trim(), 9);
    Some(splice(text, range, &payload))
}

// ---- Tolerated rewrites: spelling only.

fn reorder_attributes(text: &str) -> Option<String> {
    let mut out = text.to_owned();
    for tag in tags(text).into_iter().rev() {
        if tag.closing || tag.attrs.len() < 2 {
            continue;
        }
        let range = tag.attrs[0].span.start..tag.attrs[tag.attrs.len() - 1].span.end;
        let reversed: String = tag
            .attrs
            .iter()
            .rev()
            .map(|a| format!(" {}", text[a.span.clone()].trim_start()))
            .collect();
        out.replace_range(range, &reversed);
    }
    Some(out)
}

fn strip_formatting(text: &str) -> Option<String> {
    let tags = tags(text);
    let mut out = text.to_owned();
    for pair in tags.windows(2).rev() {
        let between = pair[0].span.end..pair[1].span.start;
        let known = |t: &Tag| VOCABULARY.contains(&t.name.as_str());
        if known(&pair[0])
            && known(&pair[1])
            && !between.is_empty()
            && text[between.clone()].trim().is_empty()
        {
            out.replace_range(between, "");
        }
    }
    Some(out)
}

fn indent_with_tabs(text: &str) -> Option<String> {
    let tags = tags(text);
    let mut out = text.to_owned();
    for pair in tags.windows(2).rev() {
        let between = pair[0].span.end..pair[1].span.start;
        let known = |t: &Tag| VOCABULARY.contains(&t.name.as_str());
        if known(&pair[0]) && known(&pair[1]) && text[between.clone()].trim().is_empty() {
            out.replace_range(between, "\r\n\t\t");
        }
    }
    Some(out)
}

fn respell_numbers(text: &str) -> Option<String> {
    let mut out = text.to_owned();
    let attrs: Vec<Attr> = coordinate_attrs(text).collect();
    for attr in attrs.into_iter().rev() {
        let raw = &text[attr.value.clone()];
        if !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()) {
            out.replace_range(attr.value, &format!("{raw}.0"));
        }
    }
    Some(out)
}

fn respell_entities(text: &str) -> Option<String> {
    let mut out = text.to_owned();
    for tag in tags(text).into_iter().rev() {
        for attr in tag.attrs.iter().rev() {
            let raw = &text[attr.value.clone()];
            let respelled = raw
                .replace("&#xa;", "&#10;")
                .replace("&amp;", "&#38;")
                .replace("&gt;", ">")
                .replace("&quot;", "&#x22;");
            out.replace_range(attr.value.clone(), &respelled);
        }
    }
    Some(out)
}

fn explicit_end_tags(text: &str) -> Option<String> {
    let mut out = text.to_owned();
    for tag in tags(text).into_iter().rev() {
        if tag.self_closing {
            let slash = text[tag.span.clone()].rfind('/')? + tag.span.start;
            out.replace_range(slash..tag.span.end, &format!("></{}>", tag.name));
        }
    }
    Some(out)
}

fn recompress(text: &str) -> Option<String> {
    let mut out = text.to_owned();
    for (range, compressed) in page_contents(text).into_iter().rev() {
        if compressed {
            let inner = decode_payload(&text[range.clone()]).ok()?;
            out.replace_range(range, &format!("\n{}\n", encode_payload(&inner, 1)));
        }
    }
    Some(out)
}

fn toggle_declaration(text: &str) -> Option<String> {
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    Some(match body.strip_prefix("<?xml") {
        Some(rest) => rest[rest.find("?>")? + 2..].trim_start().to_owned(),
        None => format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{body}"),
    })
}

/// A rewrite of a file's text. `None`, or text equal to the input, means the file
/// has nothing for this rewrite to act on.
#[derive(Clone, Copy)]
pub struct Rewrite {
    pub name: &'static str,
    pub what: &'static str,
    edit: fn(&str) -> Option<String>,
    /// Whether the edit is also tried inside compressed pages.
    in_pages: bool,
}

impl Rewrite {
    /// The rewritten file, or `None` when the rewrite does not apply to it.
    pub fn apply(&self, bytes: &[u8]) -> Option<Vec<u8>> {
        let text = std::str::from_utf8(bytes).ok()?;
        let changed = if self.in_pages {
            in_any_page(text, self.edit)
        } else {
            (self.edit)(text)
        };
        changed.filter(|c| c != text).map(String::into_bytes)
    }
}

const fn page(name: &'static str, what: &'static str, edit: fn(&str) -> Option<String>) -> Rewrite {
    Rewrite {
        name,
        what,
        edit,
        in_pages: true,
    }
}

const fn file(name: &'static str, what: &'static str, edit: fn(&str) -> Option<String>) -> Rewrite {
    Rewrite {
        name,
        what,
        edit,
        in_pages: false,
    }
}

/// The seeded losses. Each must be flagged by the XML check on every file it
/// applies to.
pub const LOSSES: &[Rewrite] = &[
    page("drop-unknown-attribute", "Drops one attribute draw.io does not define from a known element", drop_unknown_attribute),
    page("reorder-cells", "Swaps the last two cells of a page", reorder_cells),
    page("drop-last-cell", "Drops the last cell of a page", drop_last_cell),
    file("compressed-to-plain", "Writes one compressed page as plain XML", compressed_to_plain),
    file("plain-to-compressed", "Writes one plain page compressed", plain_to_compressed),
    page("trim-value", "Trims leading and trailing whitespace of one label", trim_value),
    page("collapse-value-spaces", "Collapses repeated spaces in one label", collapse_value_whitespace),
    page("newline-written-literally", "Writes one newline reference in an attribute as a literal line break, which XML reads back as a space", newline_written_literally),
    page("double-escape", "Escapes one already escaped angle bracket in a label a second time", double_escape),
    page("unescape-once", "Unescapes one doubly escaped ampersand in a label", unescape_once),
    page("truncate-long-value", "Cuts one label off after 4,096 characters", truncate_long_value),
    page("sanitise-html", "Removes script content or an event handler from one label", sanitise_html),
    page("tidy-html", "Rewrites br tags in one label to a single spelling", tidy_html),
    page("drop-empty-value", "Drops one empty value or style attribute", drop_empty_value),
    page("normalise-style", "Rewrites one style: drops empty segments, merges duplicate keys, trims spaces, adds the final separator", normalise_style),
    page("sort-style-keys", "Sorts the segments of one style", sort_style_keys),
    page("drop-unknown-style-key", "Drops one style key draw.io does not define", drop_unknown_style_key),
    page("lowercase-colours", "Writes the hex colours of one style in lower case", lowercase_colours),
    page("drop-wrapper-property", "Drops one custom property of a UserObject or object", drop_wrapper_property),
    page("drop-wrapper-link", "Drops the link or tooltip of one wrapper", drop_wrapper_link),
    page("object-to-userobject", "Renames one object wrapper to UserObject", object_to_user_object),
    page("unwrap-wrapper", "Replaces one wrapper by a plain cell that keeps only its id and label", unwrap_wrapper),
    page("renumber-ids", "Renumbers every cell id of a page consecutively, keeping references consistent", renumber_ids),
    page("round-coordinate", "Rounds one fractional coordinate to an integer", round_coordinate),
    page("coordinate-through-f32", "Passes one coordinate through a 32-bit float", coordinate_through_f32),
    page("write-default-attribute", "Writes x=\"0\" on one geometry that had no x", write_default_attribute),
    page("drop-empty-element", "Drops one empty offset point or empty waypoint array", drop_empty_element),
    page("drop-comment-adjacent-element", "Drops the element that follows a comment", drop_comment_adjacent_element),
    page("drop-comment", "Drops one comment", drop_comment),
    page("drop-processing-instruction", "Drops one processing instruction", drop_instruction),
    page("drop-unknown-element", "Drops one element draw.io does not define, with its content", drop_unknown_element),
    page("trim-unknown-text", "Trims the text inside one unknown element", trim_unknown_text),
    file("touch-modified", "Changes the modified time on mxfile", touch_modified),
    file("drop-file-attribute", "Drops one mxfile attribute", drop_file_attribute),
    page("drop-model-attribute", "Drops one mxGraphModel attribute", drop_model_attribute),
    file("trim-page-name", "Trims whitespace around one page name", trim_page_name),
    file("reorder-pages", "Swaps the first two pages", reorder_pages),
    file("drop-last-page", "Drops the last page", drop_last_page),
];

/// Rewrites that change spelling only. The XML check must pass every one of them
/// on every file.
pub const TOLERATED: &[Rewrite] = &[
    file("reorder-attributes", "Reverses the attribute order of every tag", reorder_attributes),
    file("strip-formatting", "Removes the whitespace between draw.io elements", strip_formatting),
    file("indent-with-tabs", "Puts a Windows line break and tabs between draw.io elements", indent_with_tabs),
    file("respell-numbers", "Writes integer coordinates with a trailing .0", respell_numbers),
    file("respell-entities", "Writes newline, ampersand, quote and greater-than in attributes with other references", respell_entities),
    file("explicit-end-tags", "Writes every self-closing tag with an end tag", explicit_end_tags),
    file("recompress", "Compresses every compressed page again at another level, with line breaks around the payload", recompress),
    file("toggle-xml-declaration", "Adds an XML declaration, or removes the one present", toggle_declaration),
];

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<mxfile host="h" modified="m" etag="e">
  <diagram id="p" name=" P ">
    <mxGraphModel dx="1" grid="1" future="x">
      <root>
        <mxCell id="0"/>
        <mxCell id="1" parent="0"/>
        <!-- note -->
        <UserObject label="  L &amp;amp; &lt;br/&gt;  two" owner="o" link="l" id="w">
          <mxCell style="a=1;;a=2;fillColor=#DAE8FC" vertex="1" parent="1">
            <mxGeometry y="20.5" width="80" height="40" as="geometry"/>
          </mxCell>
        </UserObject>
        <mxCell id="e" value="" style="x" edge="1" parent="1" source="w">
          <mxGeometry relative="1" as="geometry"><mxPoint as="offset"/></mxGeometry>
        </mxCell>
      </root>
    </mxGraphModel>
  </diagram>
  <diagram id="q" name="Q">PLACEHOLDER</diagram>
</mxfile>
"#;

    fn sample() -> String {
        let inner = r#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/><mxCell id="z" value="a%20b + c" vertex="1" parent="1"/></root></mxGraphModel>"#;
        SAMPLE.replace("PLACEHOLDER", &encode_payload(inner, 9))
    }

    #[test]
    fn payload_round_trips() {
        let inner = "<a v=\"100% + 1 \u{65e5}\u{672c} ~!*'()\"/>";
        assert_eq!(decode_payload(&encode_payload(inner, 9)).unwrap(), inner);
    }

    #[test]
    fn scanner_reads_attributes_in_both_quote_styles() {
        let tags = tags("<a x='1 \"q\"' y = \"2>3\"/><!-- <b/> --><c></c>");
        assert_eq!(tags.len(), 3);
        assert_eq!(tags[0].attrs.len(), 2);
        assert!(tags[0].self_closing);
        assert_eq!(tags[1].name, "c");
        assert!(tags[2].closing);
    }

    #[test]
    fn every_loss_and_rewrite_keeps_the_sample_well_formed() {
        let text = sample();
        for rewrite in LOSSES.iter().chain(TOLERATED) {
            if let Some(out) = rewrite.apply(text.as_bytes()) {
                super::super::xml::parse_bytes(&out)
                    .unwrap_or_else(|e| panic!("{}: {e}", rewrite.name));
            }
        }
    }

    #[test]
    fn most_losses_apply_to_the_sample() {
        let text = sample();
        let applied = LOSSES
            .iter()
            .filter(|l| l.apply(text.as_bytes()).is_some())
            .count();
        assert!(applied >= 28, "{applied} of {}", LOSSES.len());
    }
}
