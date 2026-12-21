//! Writes a parsed `.drawio` file ([`Tree`]) back as text. Used to produce the
//! expected files of the edit judge and the outputs of its seeded faulty editors.
//!
//! The writer is free in everything the round-trip equivalence leaves free
//! (attribute order, formatting whitespace, the bytes of a compressed payload,
//! namespace prefixes) and exact in everything else: parsing what it writes
//! gives the tree it was given.

use std::io::Write as _;

use base64::Engine as _;

use crate::roundtrip::xml::{Element, Name, Node, PageForm, Tree, VOCABULARY};

const XML_NAMESPACE: &str = "http://www.w3.org/XML/1998/namespace";

/// Attributes written first, in this order; the rest follow alphabetically.
const FIRST: &[&str] = &[
    "id",
    "name",
    "label",
    "value",
    "style",
    "parent",
    "vertex",
    "edge",
    "source",
    "target",
    "connectable",
    "visible",
    "collapsed",
    "x",
    "y",
    "width",
    "height",
    "relative",
    "as",
];

/// Characters `encodeURIComponent` leaves alone, besides letters and digits.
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

/// Encodes page XML the way draw.io stores a compressed page: percent-encoding,
/// raw deflate, base64.
pub fn encode_payload(xml: &str) -> String {
    let escaped = percent_encoding::utf8_percent_encode(xml, COMPONENT).to_string();
    let mut encoder =
        flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    // Writing to a Vec cannot fail.
    let _ = encoder.write_all(escaped.as_bytes());
    let bytes = encoder.finish().unwrap_or_default();
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn escape(text: &str, attribute: bool, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            '\t' if attribute => out.push_str("&#9;"),
            '\n' if attribute => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            c => out.push(c),
        }
    }
}

fn is_blank(text: &str) -> bool {
    text.chars().all(|c| matches!(c, ' ' | '\t' | '\n' | '\r'))
}

struct Writer {
    out: String,
}

impl Writer {
    /// The prefix for a namespace, declared on the element being written.
    fn prefix(namespace: &str, declared: &mut Vec<String>) -> String {
        if namespace == XML_NAMESPACE {
            return "xml".to_owned();
        }
        let at = declared
            .iter()
            .position(|n| n == namespace)
            .unwrap_or_else(|| {
                declared.push(namespace.to_owned());
                declared.len() - 1
            });
        format!("ns{at}")
    }

    fn qualified(name: &Name, declared: &mut Vec<String>) -> String {
        match &name.namespace {
            Some(ns) => format!("{}:{}", Self::prefix(ns, declared), name.local),
            None => name.local.clone(),
        }
    }

    fn element(&mut self, e: &Element, depth: usize, pretty: bool) {
        let mut declared = Vec::new();
        let tag = Self::qualified(&e.name, &mut declared);
        self.out.push('<');
        self.out.push_str(&tag);
        let mut attributes: Vec<(&Name, &String)> = e.attributes.iter().collect();
        attributes.sort_by_key(|(name, _)| {
            let rank = if name.namespace.is_none() {
                FIRST.iter().position(|f| *f == name.local)
            } else {
                None
            };
            (rank.unwrap_or(FIRST.len()), (*name).clone())
        });
        for (name, value) in attributes {
            let name = Self::qualified(name, &mut declared);
            self.out.push(' ');
            self.out.push_str(&name);
            self.out.push_str("=\"");
            escape(value, true, &mut self.out);
            self.out.push('"');
        }
        for (i, namespace) in declared.iter().enumerate() {
            self.out.push_str(&format!(" xmlns:ns{i}=\""));
            escape(namespace, true, &mut self.out);
            self.out.push('"');
        }

        if e.form == Some(PageForm::Compressed) {
            let mut inner = Writer { out: String::new() };
            for child in &e.children {
                inner.node(child, 0, false);
            }
            self.out.push('>');
            self.out.push_str(&encode_payload(&inner.out));
            self.out.push_str(&format!("</{tag}>"));
            return;
        }
        if e.children.is_empty() {
            self.out.push_str("/>");
            return;
        }
        self.out.push('>');
        // Line breaks and indentation may be added only where the comparison
        // drops whitespace-only text: inside a format element, and inside any
        // element that has child elements and no other text.
        let has_elements = e.children.iter().any(|c| matches!(c, Node::Element(_)));
        let has_text = e.children.iter().any(|c| matches!(c, Node::Text(_)));
        let vocabulary = e.name.namespace.is_none() && VOCABULARY.contains(&e.name.local.as_str());
        let break_lines = pretty
            && e.form != Some(PageForm::Undecodable)
            && !has_text
            && (vocabulary || has_elements);
        for child in &e.children {
            if break_lines {
                self.out.push('\n');
                self.out.push_str(&"  ".repeat(depth + 1));
            }
            self.node(child, depth + 1, pretty && break_lines);
        }
        if break_lines {
            self.out.push('\n');
            self.out.push_str(&"  ".repeat(depth));
        }
        self.out.push_str(&format!("</{tag}>"));
    }

    fn node(&mut self, node: &Node, depth: usize, pretty: bool) {
        match node {
            Node::Element(e) => self.element(e, depth, pretty),
            Node::Text(t) => escape(t, false, &mut self.out),
            Node::Comment(t) => {
                self.out.push_str("<!--");
                self.out.push_str(t);
                self.out.push_str("-->");
            }
            Node::Instruction { target, value } => {
                self.out.push_str("<?");
                self.out.push_str(target);
                if !value.is_empty() {
                    self.out.push(' ');
                    self.out.push_str(value);
                }
                self.out.push_str("?>");
            }
        }
    }
}

/// The file as text.
pub fn to_xml(tree: &Tree) -> String {
    let mut writer = Writer { out: String::new() };
    for node in &tree.nodes {
        if matches!(node, Node::Text(t) if is_blank(t)) {
            continue;
        }
        writer.node(node, 0, true);
        writer.out.push('\n');
    }
    writer.out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roundtrip::xml::{compare_trees, decode_payload, parse};

    fn round(text: &str) {
        let tree = parse(text).unwrap();
        let written = to_xml(&tree);
        let again = parse(&written).unwrap_or_else(|e| panic!("{e}\n{written}"));
        let c = compare_trees(&tree, &again);
        assert!(c.equal(), "{:?}\n{written}", c.differences);
        assert_eq!(tree, again, "{written}");
    }

    #[test]
    fn what_is_written_parses_to_the_same_tree() {
        round(
            r#"<?xml version="1.0"?><!-- top --><mxfile host="h" xmlns:t="urn:t" t:mark="1"><?pi some data?>
<diagram id="p" name="A &amp; &quot;B&quot;"><mxGraphModel dx="1"><root><mxCell id="0"/><mxCell id="1" parent="0"/>
<!-- between -->
<UserObject label="x&#10;y&#9;z &lt;b&gt;" id="u" k="v"><mxCell style="a=1;" vertex="1" parent="1" t:extra="e">
<mxGeometry x="1.5" width="10" height="10" as="geometry"><mxPoint x="1" as="offset"/></mxGeometry>
<t:keep a="1"> text <t:inner/> tail </t:keep><plain>  spaced  </plain></mxCell></UserObject>
</root></mxGraphModel></diagram><extra><deep/><deep2/></extra></mxfile>"#,
        );
    }

    #[test]
    fn a_compressed_page_is_written_compressed_and_decodes() {
        let inner = r#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/><mxCell id="a" value="é &amp; ü (x) ~" vertex="1" parent="1"/></root></mxGraphModel>"#;
        let file = format!(
            "<mxfile><diagram id=\"p\" name=\"P\">{}</diagram></mxfile>",
            encode_payload(inner)
        );
        let tree = parse(&file).unwrap();
        let written = to_xml(&tree);
        assert!(!written.contains("mxGraphModel"), "{written}");
        let payload = written
            .split_once("name=\"P\">")
            .and_then(|(_, rest)| rest.split_once("</diagram>"))
            .map(|(p, _)| p)
            .unwrap();
        assert!(decode_payload(payload).unwrap().contains("é &amp; ü (x) ~"));
        round(&file);
    }
}
