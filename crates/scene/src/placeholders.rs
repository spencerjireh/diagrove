// Ported from jgraph/drawio src/main/webapp/js/grapheditor/Graph.js
// (Graph.prototype.isReplacePlaceholders, replacePlaceholders, placeholderPattern and
// the page variable of getGlobalVariable) at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Placeholders in labels: with `placeholders="1"` on a `UserObject` or `object`,
//! `%name%` in the label shows the `name` property of the cell or its nearest
//! ancestor that has one. The stored label is not changed.

use std::borrow::Cow;

use diagrove_model::{Element, Page};

/// Whether the cell asks for placeholders to be replaced.
pub(crate) fn wanted(element: &Element) -> bool {
    element
        .metadata
        .iter()
        .any(|(k, v)| k == "placeholders" && v == "1")
}

/// The label as draw.io displays it. Variables that depend on the clock (`date`,
/// `time`, `timestamp`) are left as written so the render stays deterministic; they
/// are reported through `unresolved`.
pub(crate) fn replace<'a>(
    page: &Page,
    element: &'a Element,
    unresolved: &mut Vec<String>,
) -> Cow<'a, str> {
    if !wanted(element) || !element.label.contains('%') {
        return Cow::Borrowed(&element.label);
    }
    let s = element.label.as_str();
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    let mut from = 0;
    while let Some((start, end)) = next_match(s, from) {
        from = end;
        let val = &s[start..end];
        if val == "%label%" || val == "%tooltip%" {
            continue;
        }
        let tmp: Option<Cow<str>> = if start > last && s[..start].ends_with('%') {
            Some(Cow::Borrowed(&val[1..]))
        } else {
            let name = &val[1..val.len() - 1];
            lookup(page, element, name, unresolved)
        };
        out.push_str(&s[last..start]);
        out.push_str(tmp.as_deref().unwrap_or(val));
        last = end;
    }
    out.push_str(&s[last..]);
    Cow::Owned(out)
}

fn lookup<'p>(
    page: &'p Page,
    element: &'p Element,
    name: &str,
    unresolved: &mut Vec<String>,
) -> Option<Cow<'p, str>> {
    if name == "id" {
        return Some(Cow::Borrowed(&element.id));
    }
    if !name.contains('{') {
        let mut current = Some(element);
        while let Some(cell) = current {
            if let Some((_, v)) = cell.metadata.iter().find(|(k, _)| k == name) {
                return Some(Cow::Borrowed(v));
            }
            current = cell.parent.as_deref().and_then(|p| page.get(p));
        }
    }
    match name {
        "page" => Some(Cow::Borrowed(&page.name)),
        n if n == "date" || n == "time" || n == "timestamp" || n.starts_with("date{") => {
            unresolved.push(format!("%{n}%"));
            None
        }
        _ => None,
    }
}

/// The next match of draw.io's `placeholderPattern`,
/// `/%(date\{.*?\}|[^%^\{^\}^ ^"^ \'^=^;]+)%/`, at or after byte `from`.
fn next_match(s: &str, from: usize) -> Option<(usize, usize)> {
    let bytes = s.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let rest = &s[i + 1..];
            if let Some(after) = rest.strip_prefix("date{") {
                if let Some(close) = after.find("}%") {
                    return Some((i, i + 1 + 5 + close + 2));
                }
            }
            let len = rest
                .find(['%', '^', '{', '}', ' ', '"', '\'', '=', ';'])
                .unwrap_or(rest.len());
            if len > 0 && rest[len..].starts_with('%') {
                return Some((i, i + 1 + len + 1));
            }
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use diagrove_model::ElementKind;
    use diagrove_style::Style;

    fn page(elements: Vec<Element>) -> Page {
        let mut page = Page::new("p".into(), "Overview".into());
        page.replace_elements(elements);
        page
    }

    fn cell(id: &str, parent: Option<&str>, label: &str, meta: &[(&str, &str)]) -> Element {
        Element {
            id: id.to_owned(),
            parent: parent.map(str::to_owned),
            kind: ElementKind::Shape,
            label: label.into(),
            style: Style::parse(""),
            geometry: None,
            source: None,
            target: None,
            visible: true,
            connectable: true,
            collapsed: false,
            metadata: meta
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            passthrough: Vec::new(),
        }
    }

    fn shown(p: &Page, id: &str) -> String {
        replace(p, p.get(id).unwrap(), &mut Vec::new()).into_owned()
    }

    #[test]
    fn own_and_inherited_properties_replace_placeholders() {
        let p = page(vec![
            cell("g", None, "", &[("team", "Platform")]),
            cell(
                "a",
                Some("g"),
                "%name% (%team%) on %page%, %missing%, %id%",
                &[("placeholders", "1"), ("name", "API gateway")],
            ),
        ]);
        assert_eq!(
            shown(&p, "a"),
            "API gateway (Platform) on Overview, %missing%, a"
        );
    }

    #[test]
    fn only_cells_that_ask_are_replaced() {
        let p = page(vec![cell("a", None, "%name%", &[("name", "X")])]);
        assert_eq!(shown(&p, "a"), "%name%");
    }

    #[test]
    fn escapes_and_reserved_names_are_kept() {
        let p = page(vec![cell(
            "a",
            None,
            "100%% %%name% %label% 5 % 6 %a b%",
            &[("placeholders", "1"), ("name", "X")],
        )]);
        assert_eq!(shown(&p, "a"), "100%% %name% %label% 5 % 6 %a b%");
    }

    #[test]
    fn clock_variables_stay_and_are_reported() {
        let p = page(vec![cell(
            "a",
            None,
            "%date{yyyy}% %time%",
            &[("placeholders", "1")],
        )]);
        let mut unresolved = Vec::new();
        let out = replace(&p, p.get("a").unwrap(), &mut unresolved);
        assert_eq!(out, "%date{yyyy}% %time%");
        assert_eq!(unresolved, ["%date{yyyy}%", "%time%"]);
    }
}
