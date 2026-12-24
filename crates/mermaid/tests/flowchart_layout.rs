//! The flowchart's layout against docs/specs/06-mermaid.md, "Roles" and "Layout":
//! the rules hold on generated diagrams, and the same source gives the same file.

use std::collections::HashMap;

use diagrove_geom::Rect;
use diagrove_mermaid::structure::{Direction, EdgeLine, Flowchart, NodeShape};
use diagrove_mermaid::{render, Diagram, ROLE};
use diagrove_model::{Document, ElementKind, Page};
use diagrove_text::{Fonts, TextStyle};
use proptest::prelude::*;

fn fonts() -> &'static Fonts {
    static FONTS: std::sync::OnceLock<Fonts> = std::sync::OnceLock::new();
    FONTS.get_or_init(Fonts::bundled)
}

fn drawn(source: &str) -> (Flowchart, Page) {
    let r = render(source, fonts()).unwrap_or_else(|e| panic!("{e}\n{source}"));
    match r.structure {
        Diagram::Flowchart(f) => (f, r.page),
        _ => panic!("not a flowchart"),
    }
}

fn file(page: Page) -> String {
    diagrove_compat_drawio::export(&Document {
        pages: vec![page],
        ..Document::default()
    })
}

/// Every element with a role, by role: its id and its bounds on the page.
fn by_role(page: &Page) -> HashMap<String, (String, Rect)> {
    let mut out = HashMap::new();
    for e in page.elements() {
        let Some((_, role)) = e.metadata.iter().find(|(k, _)| k == ROLE) else {
            continue;
        };
        let mut r = e
            .geometry
            .as_ref()
            .map(|g| g.rect())
            .unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0));
        if e.kind == ElementKind::Shape {
            let mut at = e.parent.as_deref().and_then(|p| page.get(p));
            while let Some(p) = at {
                if let Some(g) = &p.geometry {
                    r = Rect::new(r.x + g.x, r.y + g.y, r.width, r.height);
                }
                at = p.parent.as_deref().and_then(|p| page.get(p));
            }
        }
        assert!(
            out.insert(role.clone(), (e.id.clone(), r)).is_none(),
            "role {role} twice"
        );
    }
    out
}

/// Between two ranks of nodes.
const RANK_GAP: f64 = 50.0;

fn overlap(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

fn contains(a: Rect, b: Rect) -> bool {
    a.x <= b.x && a.y <= b.y && a.x + a.width >= b.x + b.width && a.y + a.height >= b.y + b.height
}

/// Whether the target is after the source in `direction`, and by how much.
fn ahead(direction: Direction, a: Rect, b: Rect) -> f64 {
    match direction {
        Direction::TB => b.y - (a.y + a.height),
        Direction::BT => a.y - (b.y + b.height),
        Direction::LR => b.x - (a.x + a.width),
        Direction::RL => a.x - (b.x + b.width),
    }
}

/// For every node, a number that two nodes share when each reaches the other.
fn cycles(n: usize, edges: &[(usize, usize)]) -> Vec<usize> {
    let mut reach = vec![vec![false; n]; n];
    for &(a, b) in edges {
        reach[a][b] = true;
    }
    for k in 0..n {
        for i in 0..n {
            if reach[i][k] {
                for j in 0..n {
                    if reach[k][j] {
                        reach[i][j] = true;
                    }
                }
            }
        }
    }
    (0..n)
        .map(|i| {
            (0..n)
                .find(|&j| j == i || (reach[i][j] && reach[j][i]))
                .unwrap()
        })
        .collect()
}

fn inside<'a>(sub_in: &HashMap<&'a str, &'a str>, mut at: Option<&'a str>, s: &str) -> bool {
    while let Some(a) = at {
        if a == s {
            return true;
        }
        at = sub_in.get(a).copied();
    }
    false
}

/// The rules of 06, "Layout", on one source whose edges all join nodes.
fn check(source: &str) {
    let (f, page) = drawn(source);
    let roles = by_role(&page);
    let node = |id: &str| roles[&format!("node:{id}")].1;
    let subgraph = |id: &str| roles[&format!("subgraph:{id}")].1;

    // One page, one root, one layer; a role on every generated element.
    assert_eq!(page.root.as_deref(), Some("0"));
    assert_eq!(page.layers().len(), 1);
    assert_eq!(
        roles.len(),
        f.nodes.len() + f.edges.len() + f.subgraphs.len(),
        "{source}"
    );
    assert_eq!(page.elements().len(), roles.len() + 2);

    // Where everything is.
    let mut node_in: HashMap<&str, &str> = HashMap::new();
    let mut sub_in: HashMap<&str, &str> = HashMap::new();
    for s in &f.subgraphs {
        for n in &s.nodes {
            node_in.insert(n, &s.id);
        }
        for c in &s.subgraphs {
            sub_in.insert(c, &s.id);
        }
    }
    // Members are children, and labels are the texts.
    for n in &f.nodes {
        let (id, _) = &roles[&format!("node:{}", n.id)];
        let e = page.get(id).unwrap();
        assert_eq!(e.label, n.label);
        let parent = page.get(e.parent.as_deref().unwrap()).unwrap();
        match node_in.get(n.id.as_str()) {
            Some(s) => assert_eq!(parent.id, roles[&format!("subgraph:{s}")].0),
            None => assert_eq!(parent.kind, ElementKind::Structural),
        }
    }
    for s in &f.subgraphs {
        let (id, _) = &roles[&format!("subgraph:{}", s.id)];
        let e = page.get(id).unwrap();
        assert_eq!(e.label, s.title);
        let parent = page.get(e.parent.as_deref().unwrap()).unwrap();
        match sub_in.get(s.id.as_str()) {
            Some(p) => assert_eq!(parent.id, roles[&format!("subgraph:{p}")].0),
            None => assert_eq!(parent.kind, ElementKind::Structural),
        }
    }
    for (i, edge) in f.edges.iter().enumerate() {
        let (id, _) = &roles[&format!("edge:{i}")];
        let e = page.get(id).unwrap();
        assert_eq!(e.kind, ElementKind::Edge);
        assert_eq!(
            e.source.as_deref(),
            Some(roles[&format!("node:{}", edge.from)].0.as_str())
        );
        assert_eq!(
            e.target.as_deref(),
            Some(roles[&format!("node:{}", edge.to)].0.as_str())
        );
        assert_eq!(e.label, edge.label.clone().unwrap_or_default());
        assert_eq!(e.visible, edge.line != EdgeLine::Invisible);
    }

    // No overlaps; containment.
    for (i, a) in f.nodes.iter().enumerate() {
        for b in &f.nodes[i + 1..] {
            assert!(
                !overlap(node(&a.id), node(&b.id)),
                "{} and {} overlap\n{source}",
                a.id,
                b.id
            );
        }
        for s in &f.subgraphs {
            let within = inside(&sub_in, node_in.get(a.id.as_str()).copied(), &s.id);
            if within {
                assert!(
                    contains(subgraph(&s.id), node(&a.id)),
                    "{} not in {}\n{source}",
                    a.id,
                    s.id
                );
            } else {
                assert!(
                    !overlap(subgraph(&s.id), node(&a.id)),
                    "{} over {}\n{source}",
                    a.id,
                    s.id
                );
            }
        }
    }
    for (i, a) in f.subgraphs.iter().enumerate() {
        for b in &f.subgraphs[i + 1..] {
            let (ra, rb) = (subgraph(&a.id), subgraph(&b.id));
            if inside(&sub_in, sub_in.get(b.id.as_str()).copied(), &a.id) {
                assert!(contains(ra, rb), "{} not in {}\n{source}", b.id, a.id);
            } else if inside(&sub_in, sub_in.get(a.id.as_str()).copied(), &b.id) {
                assert!(contains(rb, ra), "{} not in {}\n{source}", a.id, b.id);
            } else {
                assert!(!overlap(ra, rb), "{} and {} overlap\n{source}", a.id, b.id);
            }
        }
    }

    // Sizes.
    let text = TextStyle {
        size: 14.0,
        bold: false,
        italic: false,
    };
    for n in &f.nodes {
        let r = node(&n.id);
        let label = fonts().layout(&n.label, &text, None);
        assert!(
            r.width >= label.width && r.height >= label.height,
            "{} is too small",
            n.id
        );
        if matches!(n.shape, NodeShape::Circle | NodeShape::DoubleCircle) {
            assert_eq!(r.width, r.height, "{} is not round", n.id);
        }
    }

    // Direction. The direction that governs an edge is that of the innermost subgraph
    // around both ends that has one and that no edge leaves, else the diagram's.
    let index: HashMap<&str, usize> = f
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let pairs: Vec<(usize, usize)> = f
        .edges
        .iter()
        .map(|e| (index[e.from.as_str()], index[e.to.as_str()]))
        .collect();
    let cycle = cycles(f.nodes.len(), &pairs);
    let crossed = |s: &str| {
        f.edges.iter().any(|e| {
            inside(&sub_in, node_in.get(e.from.as_str()).copied(), s)
                != inside(&sub_in, node_in.get(e.to.as_str()).copied(), s)
        })
    };
    let governs = |id: &str| {
        let mut at = node_in.get(id).copied();
        while let Some(s) = at {
            let sub = f.subgraphs.iter().find(|x| x.id == s).unwrap();
            if !crossed(s) {
                if let Some(d) = sub.direction {
                    return d;
                }
            }
            at = sub_in.get(s).copied();
        }
        f.direction
    };
    for (edge, &(a, b)) in f.edges.iter().zip(&pairs) {
        if a == b {
            continue;
        }
        let direction = governs(&edge.from);
        if cycle[a] != cycle[b] {
            assert_eq!(direction, governs(&edge.to));
            let gap = ahead(direction, node(&edge.from), node(&edge.to));
            assert!(
                gap > 0.0,
                "{} --> {} runs against {direction:?}\n{source}",
                edge.from,
                edge.to
            );
        }
        // A longer link is at least as long: a link of length n passes n ranks, so
        // its ends are n rank gaps apart or more (checked where nothing else bends
        // the ranks).
        if f.subgraphs.is_empty() && cycle.iter().enumerate().all(|(i, &c)| i == c) {
            let gap = ahead(f.direction, node(&edge.from), node(&edge.to));
            assert!(
                gap >= RANK_GAP * f64::from(edge.length),
                "{} --> {} of length {} is {gap} long\n{source}",
                edge.from,
                edge.to,
                edge.length
            );
        }
    }

    // The same source gives the same file.
    let again = drawn(source).1;
    assert_eq!(file(page), file(again));
}

const SHAPES: [(&str, &str); 14] = [
    ("[", "]"),
    ("(", ")"),
    ("([", "])"),
    ("[[", "]]"),
    ("[(", ")]"),
    ("((", "))"),
    (">", "]"),
    ("{", "}"),
    ("{{", "}}"),
    ("[/", "/]"),
    ("[\\", "\\]"),
    ("[/", "\\]"),
    ("[\\", "/]"),
    ("(((", ")))"),
];
const LINKS: [&str; 10] = [
    "-->", "---", "--->", "-.->", "==>", "---->", "~~~", "--o", "<-->", "x--x",
];
const WORDS: [&str; 6] = [
    "Go",
    "Check the stock",
    "A rather long label here",
    "x",
    "Two<br>lines",
    "Zürich 9",
];

#[derive(Clone, Debug)]
struct Shape {
    nodes: usize,
    shapes: Vec<usize>,
    words: Vec<usize>,
    edges: Vec<(usize, usize, usize, Option<usize>)>,
    /// For each subgraph: its parent (an earlier one) and its direction.
    subs: Vec<(Option<usize>, Option<usize>)>,
    /// For each node: the subgraph it is declared in.
    home: Vec<Option<usize>>,
    direction: usize,
}

fn shape() -> impl Strategy<Value = Shape> {
    (1usize..12, 0usize..5).prop_flat_map(|(nodes, count)| {
        (
            prop::collection::vec(0usize..14, nodes),
            prop::collection::vec(0usize..6, nodes),
            prop::collection::vec(
                (
                    0..nodes,
                    0..nodes,
                    0usize..10,
                    prop::option::weighted(0.3, 0usize..6),
                ),
                0..18,
            ),
            prop::collection::vec(
                (prop::option::of(0usize..5), prop::option::of(0usize..4)),
                count,
            ),
            prop::collection::vec(prop::option::weighted(0.6, 0usize..5), nodes),
            0usize..4,
        )
            .prop_map(move |(shapes, words, edges, subs, home, direction)| Shape {
                nodes,
                shapes,
                words,
                edges,
                subs: subs
                    .into_iter()
                    .enumerate()
                    .map(|(i, (p, d))| (p.filter(|&p| p < i), d))
                    .collect(),
                home: home.into_iter().map(|h| h.filter(|&h| h < count)).collect(),
                direction,
            })
    })
}

const DIRECTIONS: [&str; 4] = ["TB", "LR", "BT", "RL"];

fn source(s: &Shape) -> String {
    let mut out = format!("flowchart {}\n", DIRECTIONS[s.direction]);
    fn body(s: &Shape, at: Option<usize>, out: &mut String) {
        for n in 0..s.nodes {
            if s.home[n] == at {
                let (open, close) = SHAPES[s.shapes[n]];
                out.push_str(&format!("n{n}{open}{}{close}\n", WORDS[s.words[n]]));
            }
        }
        for (i, &(parent, direction)) in s.subs.iter().enumerate() {
            if parent == at {
                out.push_str(&format!("subgraph g{i} [Group {i}]\n"));
                if let Some(d) = direction {
                    out.push_str(&format!("direction {}\n", DIRECTIONS[d]));
                }
                body(s, Some(i), out);
                out.push_str("end\n");
            }
        }
    }
    body(s, None, &mut out);
    for &(a, b, link, label) in &s.edges {
        match label {
            Some(w) => out.push_str(&format!("n{a} {}|{}| n{b}\n", LINKS[link], WORDS[w])),
            None => out.push_str(&format!("n{a} {} n{b}\n", LINKS[link])),
        }
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn the_layout_rules_hold(s in shape()) {
        check(&source(&s));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(600))]

    /// Whatever parses is drawn: edges may end at subgraphs, subgraphs may repeat,
    /// be empty or list each other. Nodes keep apart and every element has its role.
    #[test]
    fn whatever_parses_is_drawn(pieces in prop::collection::vec(prop::sample::select(vec![
        "a", "b", "c", "d", "g1", "g2", "g3", " --> ", " --- ", " -.-> ", " ==> ", " ---> ", " & ",
        "\n", "\n", "\nsubgraph g1\n", "\nsubgraph g2 [Two]\n", "\nsubgraph g3\n", "\nsubgraph\n",
        "\nend\n", "\ndirection LR\n", "\ndirection BT\n", "[Some text]", "{Ask}", "((o))", "|w|",
    ]), 0..40)) {
        let source = format!("flowchart TB\n{}", pieces.concat());
        if let Ok(r) = render(&source, fonts()) {
            let Diagram::Flowchart(f) = r.structure else { unreachable!() };
            let roles = by_role(&r.page);
            prop_assert_eq!(roles.len(), f.nodes.len() + f.edges.len() + f.subgraphs.len());
            for (i, a) in f.nodes.iter().enumerate() {
                for b in &f.nodes[i + 1..] {
                    let (ra, rb) = (roles[&format!("node:{}", a.id)].1, roles[&format!("node:{}", b.id)].1);
                    prop_assert!(!overlap(ra, rb), "{} and {} overlap\n{}", a.id, b.id, source);
                }
            }
            for e in r.page.elements() {
                if let Some(g) = &e.geometry {
                    prop_assert!(g.x.is_finite() && g.y.is_finite() && g.width.is_finite() && g.height.is_finite());
                }
            }
        }
    }
}

#[test]
fn the_fixtures_are_drawn() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../eval/fixtures/mermaid");
    for name in ["basic", "subgraphs", "shapes-and-links", "styles"] {
        let source = std::fs::read_to_string(format!("{dir}/flowchart-{name}.mmd")).unwrap();
        check(&source);
    }
}

#[test]
fn styles_map_to_draw_io() {
    let (_, page) = drawn(
        "flowchart LR
    a{Ask} -.-> b((Ring))
    b ==> c(((Target)))
    c --o d[(Store)]
    d x--x e{{Hex}}
    e ~~~ f[/Lean/]
    f --- g[/Foot\\]
    g --> h[[Sub]]
    h --> i(Soft)
    i --> j([Pill])
    style a fill:#fee,stroke:#900,stroke-width:3px,color:#300,stroke-dasharray: 5 5
    linkStyle 6 stroke:#090,stroke-width:2px
",
    );
    let roles = by_role(&page);
    let style = |role: &str| page.get(&roles[role].0).unwrap().style.clone();
    let has = |role: &str, key: &str, value: &str| {
        assert_eq!(style(role).get(key), Some(value), "{role} {key}");
    };
    assert!(style("node:a").has_token("rhombus"));
    has("node:a", "fillColor", "#fee");
    has("node:a", "strokeColor", "#900");
    has("node:a", "strokeWidth", "3");
    has("node:a", "fontColor", "#300");
    has("node:a", "dashed", "1");
    assert!(style("node:b").has_token("ellipse"));
    assert!(style("node:c").has_token("ellipse"));
    has("node:c", "shape", "doubleEllipse");
    has("node:d", "shape", "cylinder3");
    has("node:e", "shape", "hexagon");
    has("node:f", "shape", "parallelogram");
    has("node:g", "shape", "trapezoid");
    has("node:h", "shape", "process");
    has("node:i", "rounded", "1");
    has("node:j", "rounded", "1");
    has("node:j", "arcSize", "50");

    has("edge:0", "dashed", "1");
    has("edge:0", "endArrow", "classic");
    has("edge:0", "startArrow", "none");
    let width = |role: &str| style(role).f64("strokeWidth").unwrap();
    assert!(width("edge:1") > width("edge:0"));
    has("edge:2", "endArrow", "oval");
    has("edge:3", "endArrow", "cross");
    has("edge:3", "startArrow", "cross");
    assert!(!page.get(&roles["edge:4"].0).unwrap().visible);
    has("edge:5", "endArrow", "none");
    has("edge:6", "strokeColor", "#090");
    has("edge:6", "strokeWidth", "2");
}

#[test]
fn a_subgraph_can_be_the_end_of_an_edge() {
    let (f, page) = drawn(
        "flowchart TD
    subgraph pool [Workers]
        w1 --> w2
    end
    subgraph empty [Nothing here]
    end
    queue --> pool
    pool --> done
    done --> empty
",
    );
    let roles = by_role(&page);
    assert_eq!(f.subgraphs.len(), 2);
    let edge = page.get(&roles["edge:1"].0).unwrap();
    assert_eq!(
        edge.target.as_deref(),
        Some(roles["subgraph:pool"].0.as_str())
    );
    let (queue, pool, done) = (
        roles["node:queue"].1,
        roles["subgraph:pool"].1,
        roles["node:done"].1,
    );
    assert!(queue.y + queue.height < pool.y);
    assert!(pool.y + pool.height < done.y);
    assert!(contains(pool, roles["node:w1"].1) && contains(pool, roles["node:w2"].1));
    let empty = roles["subgraph:empty"].1;
    assert!(empty.width > 0.0 && empty.height > 0.0);
    assert!(!overlap(empty, done) && !overlap(empty, pool));
}

#[test]
fn a_closed_subgraph_uses_its_own_direction() {
    let (_, page) = drawn(
        "flowchart TB
    subgraph row [Row]
        direction LR
        r1 --> r2 --> r3
    end
    subgraph open [Open]
        direction LR
        o1 --> o2
    end
    top --> bottom
    top --> o2
",
    );
    let roles = by_role(&page);
    let r = |id: &str| roles[&format!("node:{id}")].1;
    assert!(r("r1").x + r("r1").width < r("r2").x);
    assert!(r("r2").x + r("r2").width < r("r3").x);
    // An edge leaves `open`, so the diagram's direction governs in it.
    assert!(r("o1").y + r("o1").height < r("o2").y);
    assert!(r("top").y + r("top").height < r("bottom").y);
}

#[test]
fn a_large_diagram_is_drawn() {
    let mut source = String::from("flowchart LR\n");
    for i in 0..1500 {
        source.push_str(&format!("n{i}[Step {i}] --> n{}\n", (i * 7 + 3) % 1500));
        if i % 100 == 0 {
            source.push_str(&format!("subgraph g{i}\n m{i} --> k{i}\nend\n"));
        }
    }
    let start = std::time::Instant::now();
    let (f, page) = drawn(&source);
    assert!(start.elapsed() < std::time::Duration::from_secs(60));
    assert_eq!(
        by_role(&page).len(),
        f.nodes.len() + f.edges.len() + f.subgraphs.len()
    );
}
