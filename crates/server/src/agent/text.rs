//! A label as plain text (09 "Agent API contract": the `text` of an element).

use diagrove_model::Element;
use diagrove_text::html::{self, Node};

/// Elements that start and end a line.
const BLOCKS: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "center",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "li",
    "main",
    "menu",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "table",
    "tr",
    "ul",
];

/// The label of `element` as plain text: with `html=1` in the style, markup removed
/// and entities decoded, `<br>`, block ends and line breaks as `\n`; otherwise the
/// label as stored. A live Mermaid block's label is always as stored.
pub fn plain(element: &Element) -> String {
    // A live Mermaid block's label is its source: plain text whatever the style
    // says (06, "The block").
    let block = element.kind == diagrove_model::ElementKind::Shape
        && element
            .metadata
            .iter()
            .any(|(k, v)| k == "mermaid" && v == "block");
    if !block && element.style.flag("html", false) {
        from_html(&element.label)
    } else {
        element.label.clone()
    }
}

pub fn from_html(label: &str) -> String {
    let mut out = String::new();
    walk(&html::parse(label), &mut out);
    let out = out.replace("\r\n", "\n").replace('\r', "\n");
    // A block end closes its line; the last line needs no end.
    out.trim_end_matches('\n').to_owned()
}

/// Starts a new line unless the text is at the start of one.
fn line_break(out: &mut String) {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

fn walk(nodes: &[Node], out: &mut String) {
    for n in nodes {
        match n {
            Node::Text(t) => out.push_str(t),
            Node::Element(e) if e.tag == "br" => out.push('\n'),
            Node::Element(e) => {
                let block = BLOCKS.contains(&e.tag.as_str());
                let cell = matches!(e.tag.as_str(), "td" | "th");
                if block {
                    line_break(out);
                }
                walk(&e.children, out);
                if block {
                    line_break(out);
                } else if cell && !out.is_empty() && !out.ends_with(['\n', '\t']) {
                    out.push('\t');
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::from_html;

    #[test]
    fn markup_and_entities() {
        assert_eq!(from_html("<b>Receive</b> order"), "Receive order");
        assert_eq!(from_html("a &amp; b &lt;c&gt;"), "a & b <c>");
        assert_eq!(from_html("Check with<br>finance"), "Check with\nfinance");
        assert_eq!(from_html("<div>one</div><div>two</div>"), "one\ntwo");
        assert_eq!(from_html("one<div>two</div>three"), "one\ntwo\nthree");
        assert_eq!(from_html("<p>one<br></p><p>two</p>"), "one\ntwo");
        assert_eq!(from_html("line\r\nbreak"), "line\nbreak");
        assert_eq!(from_html(""), "");
    }
}
