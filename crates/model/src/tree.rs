//! Structure queries and the validity rules of a page
//! (docs/specs/03-document-model.md, "Invariants").

use std::collections::{HashMap, HashSet};

use crate::{Element, ElementKind, Page};

/// A broken structural rule found by [`Page::validate`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Invalid {
    /// The page's `root` is unset or names a missing element.
    NoRoot,
    /// An element's `parent` names no element of the page.
    MissingParent { id: String, parent: String },
    /// An element other than the root has no parent.
    Orphan { id: String },
    /// Following `parent` from this element never reaches the root.
    Cycle { id: String },
    /// An edge terminal names no element of the page. Readers treat such an end as
    /// unconnected; a single replica never produces one, concurrent edits can.
    DanglingTerminal {
        edge: String,
        source: bool,
        terminal: String,
    },
}

impl Page {
    /// The parent element of `id`, when both exist.
    pub fn parent_of(&self, id: &str) -> Option<&Element> {
        self.get(self.get(id)?.parent.as_deref()?)
    }

    /// Ancestors of `id` from its parent outwards. Stops at a missing parent and, in
    /// a malformed page, when it meets a cycle.
    pub fn ancestors<'a>(&'a self, id: &str) -> impl Iterator<Item = &'a Element> + 'a {
        let mut cur = self.parent_of(id);
        let mut steps = 0;
        std::iter::from_fn(move || {
            let e = cur?;
            steps += 1;
            cur = if steps > self.elements().len() {
                None
            } else {
                e.parent.as_deref().and_then(|p| self.get(p))
            };
            Some(e)
        })
    }

    /// True when `ancestor` is `id` itself or one of its ancestors.
    pub fn is_self_or_ancestor(&self, ancestor: &str, id: &str) -> bool {
        ancestor == id || self.ancestors(id).any(|e| e.id == ancestor)
    }

    /// IDs of `id` and everything below it, in document order.
    pub fn subtree(&self, id: &str) -> Vec<&str> {
        let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
        for e in self.elements() {
            if let Some(p) = e.parent.as_deref() {
                children.entry(p).or_default().push(&e.id);
            }
        }
        let mut seen: HashSet<&str> = HashSet::new();
        let mut stack = Vec::new();
        if let Some(e) = self.get(id) {
            stack.push(e.id.as_str());
        }
        while let Some(cur) = stack.pop() {
            if seen.insert(cur) {
                if let Some(kids) = children.get(cur) {
                    stack.extend(kids.iter().copied());
                }
            }
        }
        self.elements()
            .iter()
            .map(|e| e.id.as_str())
            .filter(|i| seen.contains(i))
            .collect()
    }

    /// Elements in paint order: each parent before its children, children in document
    /// order. Equal to [`Page::elements`] for a page saved by draw.io; differs when a
    /// file lists a child before its parent or interleaves two subtrees. Elements
    /// not reachable from a parentless element are left out.
    pub fn tree_order(&self) -> Vec<&Element> {
        let mut children: HashMap<&str, Vec<&Element>> = HashMap::new();
        let mut tops = Vec::new();
        for e in self.elements() {
            match e.parent.as_deref() {
                Some(p) => children.entry(p).or_default().push(e),
                None => tops.push(e),
            }
        }
        let mut out = Vec::with_capacity(self.elements().len());
        let mut seen: HashSet<&str> = HashSet::new();
        let mut stack: Vec<&Element> = tops.into_iter().rev().collect();
        while let Some(e) = stack.pop() {
            if !seen.insert(&e.id) {
                continue;
            }
            out.push(e);
            if let Some(kids) = children.get(e.id.as_str()) {
                stack.extend(kids.iter().rev().copied());
            }
        }
        out
    }

    /// The element an edge end is connected to. `None` when the end is free or names
    /// a missing element (which reads as free).
    pub fn terminal(&self, edge: &Element, source: bool) -> Option<&Element> {
        let id = if source { &edge.source } else { &edge.target };
        self.get(id.as_deref()?)
    }

    /// Edges whose source or target is `id`, in document order.
    pub fn edges_of<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.elements().iter().filter(move |e| {
            e.kind == ElementKind::Edge
                && (e.source.as_deref() == Some(id) || e.target.as_deref() == Some(id))
        })
    }

    /// Checks the structural rules. An empty result means: there is a root, every
    /// other element has an existing parent, parents form a tree under the root, and
    /// every connected edge end names an existing element.
    pub fn validate(&self) -> Vec<Invalid> {
        let mut out = Vec::new();
        let root = self.root.as_deref().filter(|r| self.contains(r));
        if root.is_none() {
            out.push(Invalid::NoRoot);
        }
        // 0 unknown, 1 reaches a parentless element, 2 does not.
        let mut state: HashMap<&str, u8> = HashMap::new();
        for e in self.elements() {
            match e.parent.as_deref() {
                None => {
                    if Some(e.id.as_str()) != root {
                        out.push(Invalid::Orphan { id: e.id.clone() });
                    }
                }
                Some(p) if !self.contains(p) => out.push(Invalid::MissingParent {
                    id: e.id.clone(),
                    parent: p.to_owned(),
                }),
                Some(_) => {}
            }
            let mut path = Vec::new();
            let mut cur = Some(e);
            let verdict = loop {
                let Some(c) = cur else { break 1 };
                match state.get(c.id.as_str()) {
                    Some(&v) => break v,
                    None if path.contains(&c.id.as_str()) => break 2,
                    None => {}
                }
                path.push(c.id.as_str());
                cur = match c.parent.as_deref() {
                    None => None,
                    Some(p) => match self.get(p) {
                        Some(next) => Some(next),
                        // Reported as a missing parent above; not a cycle.
                        None => break 1,
                    },
                };
            };
            for id in path {
                state.insert(id, verdict);
            }
            if verdict == 2 {
                out.push(Invalid::Cycle { id: e.id.clone() });
            }
            if e.kind == ElementKind::Edge {
                for (source, end) in [(true, &e.source), (false, &e.target)] {
                    if let Some(t) = end.as_deref().filter(|t| !self.contains(t)) {
                        out.push(Invalid::DanglingTerminal {
                            edge: e.id.clone(),
                            source,
                            terminal: t.to_owned(),
                        });
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use diagrove_style::Style;

    fn el(id: &str, parent: Option<&str>, kind: ElementKind) -> Element {
        Element {
            id: id.to_owned(),
            parent: parent.map(str::to_owned),
            kind,
            label: String::new(),
            style: Style::default(),
            geometry: None,
            source: None,
            target: None,
            visible: true,
            connectable: true,
            collapsed: false,
            metadata: Vec::new(),
            passthrough: Vec::new(),
        }
    }

    fn page(cells: &[(&str, Option<&str>)]) -> Page {
        let mut p = Page::new("p".into(), "P".into());
        for (id, parent) in cells {
            p.push(el(id, *parent, ElementKind::Shape));
        }
        p.root = Some("0".into());
        p
    }

    #[test]
    fn subtree_and_tree_order() {
        // `c` (child of `g`) is listed before its parent, and `x` between them.
        let p = page(&[
            ("0", None),
            ("1", Some("0")),
            ("c", Some("g")),
            ("x", Some("1")),
            ("g", Some("1")),
            ("d", Some("g")),
        ]);
        assert!(p.validate().is_empty());
        assert_eq!(p.subtree("g"), vec!["c", "g", "d"]);
        let order: Vec<&str> = p.tree_order().iter().map(|e| e.id.as_str()).collect();
        assert_eq!(order, vec!["0", "1", "x", "g", "c", "d"]);
        assert!(p.is_self_or_ancestor("1", "d"));
        assert!(!p.is_self_or_ancestor("x", "d"));
        assert_eq!(p.ancestors("d").count(), 3);
    }

    #[test]
    fn validate_reports_each_rule() {
        let mut p = page(&[
            ("0", None),
            ("1", Some("0")),
            ("a", Some("b")),
            ("b", Some("a")),
            ("m", Some("nope")),
            ("o", None),
        ]);
        let mut e = el("e", Some("1"), ElementKind::Edge);
        e.source = Some("gone".into());
        e.target = Some("1".into());
        p.push(e);
        let v = p.validate();
        assert!(v.contains(&Invalid::Cycle { id: "a".into() }));
        assert!(v.contains(&Invalid::Cycle { id: "b".into() }));
        assert!(v.contains(&Invalid::MissingParent {
            id: "m".into(),
            parent: "nope".into()
        }));
        assert!(v.contains(&Invalid::Orphan { id: "o".into() }));
        assert!(v.contains(&Invalid::DanglingTerminal {
            edge: "e".into(),
            source: true,
            terminal: "gone".into()
        }));
        assert_eq!(v.len(), 5);
        p.root = None;
        assert!(p.validate().contains(&Invalid::NoRoot));
    }

    #[test]
    fn insert_remove_keep_the_index() {
        let mut p = page(&[("0", None), ("1", Some("0")), ("a", Some("1"))]);
        assert!(p.insert(1, el("z", Some("0"), ElementKind::Structural)));
        assert!(!p.insert(0, el("a", None, ElementKind::Shape)));
        assert_eq!(p.position("a"), Some(3));
        assert_eq!(p.remove("z").map(|e| e.id), Some("z".to_owned()));
        assert_eq!(p.position("a"), Some(2));
        assert_eq!(p.get("a").map(|e| e.id.as_str()), Some("a"));
        assert!(p.remove("z").is_none());
        p.get_mut("a").unwrap().label = "A".into();
        assert_eq!(p.get("a").unwrap().label, "A");
        assert_eq!(
            p.replace_elements(vec![el("q", None, ElementKind::Shape); 2]),
            1
        );
        assert_eq!(p.elements().len(), 1);
    }
}
