//! What `compound::layout` guarantees, on generated graphs.

use diagrove_geom::Rect;
use diagrove_graphlayout::compound::{layout, Cluster, Edge, End, Graph, Node, Options, Placement};
use diagrove_graphlayout::Direction;
use proptest::prelude::*;

const EPS: f64 = 1e-6;

fn overlap(a: &Rect, b: &Rect) -> bool {
    a.x + a.width > b.x + EPS
        && b.x + b.width > a.x + EPS
        && a.y + a.height > b.y + EPS
        && b.y + b.height > a.y + EPS
}

fn contains(outer: &Rect, inner: &Rect) -> bool {
    inner.x >= outer.x - EPS
        && inner.y >= outer.y - EPS
        && inner.x + inner.width <= outer.x + outer.width + EPS
        && inner.y + inner.height <= outer.y + outer.height + EPS
}

fn direction() -> impl Strategy<Value = Direction> {
    prop_oneof![
        Just(Direction::Down),
        Just(Direction::Up),
        Just(Direction::Right),
        Just(Direction::Left),
    ]
}

#[derive(Clone, Debug)]
struct Shape {
    nodes: Vec<(u8, u8, Option<usize>)>,
    clusters: Vec<(Option<usize>, Option<Direction>, bool)>,
    edges: Vec<(usize, usize, u32, bool)>,
    cluster_ends: Vec<(usize, usize, bool)>,
}

fn shape(max_nodes: usize, max_clusters: usize) -> impl Strategy<Value = Shape> {
    (1..=max_nodes, 0..=max_clusters).prop_flat_map(|(n, m)| {
        let nodes = proptest::collection::vec(
            (
                10u8..120,
                10u8..80,
                proptest::option::weighted(0.6, 0..m.max(1)),
            ),
            n,
        );
        let clusters = proptest::collection::vec(
            (
                proptest::option::weighted(0.5, 0..m.max(1)),
                proptest::option::weighted(0.3, direction()),
                any::<bool>(),
            ),
            m,
        );
        let edges = proptest::collection::vec((0..n, 0..n, 1u32..4, any::<bool>()), 0..=2 * n);
        let cluster_ends =
            proptest::collection::vec((0..n, 0..m.max(1), any::<bool>()), 0..=m.min(3));
        (nodes, clusters, edges, cluster_ends).prop_map(move |(nodes, clusters, edges, ends)| {
            Shape {
                nodes: nodes
                    .into_iter()
                    .map(|(w, h, c)| (w, h, c.filter(|_| m > 0)))
                    .collect(),
                // A parent with a smaller index only: a tree.
                clusters: clusters
                    .into_iter()
                    .enumerate()
                    .map(|(c, (p, d, t))| (p.filter(|&p| p < c), d, t))
                    .collect(),
                edges,
                cluster_ends: if m == 0 { Vec::new() } else { ends },
            }
        })
    })
}

fn graph(s: &Shape, dir: Direction, with_cluster_ends: bool, with_directions: bool) -> Graph {
    let mut edges: Vec<Edge> = s
        .edges
        .iter()
        .map(|&(a, b, len, label)| Edge {
            source: End::Node(a),
            target: End::Node(b),
            min_len: len,
            label: label.then_some((40.0, 16.0)),
        })
        .collect();
    if with_cluster_ends {
        for &(node, cluster, into) in &s.cluster_ends {
            let (source, target) = if into {
                (End::Node(node), End::Cluster(cluster))
            } else {
                (End::Cluster(cluster), End::Node(node))
            };
            edges.push(Edge {
                source,
                target,
                min_len: 1,
                label: None,
            });
        }
    }
    Graph {
        direction: dir,
        options: Options::default(),
        nodes: s
            .nodes
            .iter()
            .map(|&(w, h, c)| Node {
                width: f64::from(w),
                height: f64::from(h),
                cluster: c,
            })
            .collect(),
        clusters: s
            .clusters
            .iter()
            .map(|&(p, d, title)| Cluster {
                parent: p,
                direction: d.filter(|_| with_directions),
                padding: 12.0,
                title: if title { (70.0, 18.0) } else { (0.0, 0.0) },
            })
            .collect(),
        edges,
    }
}

/// Whether cluster `inner` is `outer` or inside it.
fn within(g: &Graph, mut inner: Option<usize>, outer: usize) -> bool {
    while let Some(c) = inner {
        if c == outer {
            return true;
        }
        inner = g.clusters[c].parent;
    }
    false
}

fn check_boxes(g: &Graph, p: &Placement) -> Result<(), TestCaseError> {
    let n = g.nodes.len();
    for r in p.nodes.iter().chain(&p.clusters) {
        prop_assert!(r.x.is_finite() && r.y.is_finite() && r.width.is_finite());
        prop_assert!(r.x >= -EPS && r.y >= -EPS, "{r:?} is off the page");
    }
    for i in 0..n {
        prop_assert!((p.nodes[i].width - g.nodes[i].width).abs() < EPS);
        prop_assert!((p.nodes[i].height - g.nodes[i].height).abs() < EPS);
        for j in i + 1..n {
            prop_assert!(
                !overlap(&p.nodes[i], &p.nodes[j]),
                "nodes {i} and {j} overlap: {:?} {:?}",
                p.nodes[i],
                p.nodes[j]
            );
        }
        for c in 0..g.clusters.len() {
            if within(g, g.nodes[i].cluster, c) {
                prop_assert!(
                    contains(&p.clusters[c], &p.nodes[i]),
                    "cluster {c} {:?} does not contain node {i} {:?}",
                    p.clusters[c],
                    p.nodes[i]
                );
            } else {
                prop_assert!(
                    !overlap(&p.clusters[c], &p.nodes[i]),
                    "cluster {c} {:?} overlaps node {i} {:?}",
                    p.clusters[c],
                    p.nodes[i]
                );
            }
        }
    }
    for c in 0..g.clusters.len() {
        for d in 0..g.clusters.len() {
            if c == d {
                continue;
            }
            if within(g, g.clusters[d].parent, c) {
                prop_assert!(
                    contains(&p.clusters[c], &p.clusters[d]),
                    "cluster {c} {:?} does not contain cluster {d} {:?}",
                    p.clusters[c],
                    p.clusters[d]
                );
            } else if !within(g, g.clusters[c].parent, d) {
                prop_assert!(
                    !overlap(&p.clusters[c], &p.clusters[d]),
                    "clusters {c} and {d} overlap: {:?} {:?}",
                    p.clusters[c],
                    p.clusters[d]
                );
            }
        }
    }
    for route in &p.edges {
        for q in &route.points {
            prop_assert!(q.x.is_finite() && q.y.is_finite());
        }
    }
    Ok(())
}

/// The strongly connected component of every node (Kosaraju, without recursion).
fn components(n: usize, edges: &[(usize, usize)]) -> Vec<usize> {
    let mut out = vec![Vec::new(); n];
    let mut inc = vec![Vec::new(); n];
    for &(a, b) in edges {
        out[a].push(b);
        inc[b].push(a);
    }
    let mut seen = vec![false; n];
    let mut finish = Vec::new();
    for root in 0..n {
        if seen[root] {
            continue;
        }
        seen[root] = true;
        let mut stack = vec![(root, 0usize)];
        while let Some(top) = stack.last_mut() {
            let (v, at) = *top;
            if at < out[v].len() {
                top.1 += 1;
                let w = out[v][at];
                if !seen[w] {
                    seen[w] = true;
                    stack.push((w, 0));
                }
            } else {
                finish.push(v);
                stack.pop();
            }
        }
    }
    let mut comp = vec![usize::MAX; n];
    let mut count = 0;
    for &root in finish.iter().rev() {
        if comp[root] != usize::MAX {
            continue;
        }
        comp[root] = count;
        let mut stack = vec![root];
        while let Some(v) = stack.pop() {
            for &w in &inc[v] {
                if comp[w] == usize::MAX {
                    comp[w] = count;
                    stack.push(w);
                }
            }
        }
        count += 1;
    }
    comp
}

/// Target after source in the direction, with a gap.
fn gap(dir: Direction, a: &Rect, b: &Rect) -> f64 {
    match dir {
        Direction::Down => b.y - (a.y + a.height),
        Direction::Up => a.y - (b.y + b.height),
        Direction::Right => b.x - (a.x + a.width),
        Direction::Left => a.x - (b.x + b.width),
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 300, ..ProptestConfig::default() })]

    #[test]
    fn boxes_keep_apart_and_clusters_hold_their_members(
        s in shape(14, 5),
        dir in direction(),
    ) {
        let g = graph(&s, dir, true, true);
        let p = layout(&g);
        check_boxes(&g, &p)?;
        prop_assert_eq!(&p, &layout(&g), "not deterministic");
    }

    #[test]
    fn edges_off_cycles_point_in_the_direction(
        s in shape(14, 5),
        dir in direction(),
    ) {
        let g = graph(&s, dir, false, false);
        let p = layout(&g);
        check_boxes(&g, &p)?;
        let pairs: Vec<(usize, usize)> = s.edges.iter().map(|&(a, b, _, _)| (a, b)).collect();
        let comp = components(g.nodes.len(), &pairs);
        let shortest = Options::default().rank_gap;
        for &(a, b, len, _) in &s.edges {
            if comp[a] == comp[b] {
                continue;
            }
            let d = gap(dir, &p.nodes[a], &p.nodes[b]);
            prop_assert!(d > 0.0, "edge {a} to {b} points back: {d}");
            prop_assert!(
                d >= f64::from(len) * shortest - EPS,
                "edge {a} to {b} of length {len} spans {d}"
            );
        }
    }

    #[test]
    fn a_cluster_with_its_own_direction_and_no_edge_out_uses_it(
        sizes in proptest::collection::vec((10u8..90, 10u8..60), 2..7),
        outer in direction(),
        own in direction(),
    ) {
        // A chain inside one cluster, and a chain outside it.
        let k = sizes.len();
        let mut nodes: Vec<Node> = sizes
            .iter()
            .map(|&(w, h)| Node { width: f64::from(w), height: f64::from(h), cluster: Some(0) })
            .collect();
        nodes.push(Node { width: 50.0, height: 30.0, cluster: None });
        nodes.push(Node { width: 50.0, height: 30.0, cluster: None });
        let mut edges: Vec<Edge> = (1..k)
            .map(|i| Edge { source: End::Node(i - 1), target: End::Node(i), min_len: 1, label: None })
            .collect();
        edges.push(Edge { source: End::Node(k), target: End::Node(k + 1), min_len: 1, label: None });
        let g = Graph {
            direction: outer,
            options: Options::default(),
            nodes,
            clusters: vec![Cluster { parent: None, direction: Some(own), padding: 10.0, title: (30.0, 14.0) }],
            edges,
        };
        let p = layout(&g);
        check_boxes(&g, &p)?;
        for i in 1..k {
            prop_assert!(gap(own, &p.nodes[i - 1], &p.nodes[i]) > 0.0);
        }
        prop_assert!(gap(outer, &p.nodes[k], &p.nodes[k + 1]) > 0.0);
    }
}

#[test]
fn bad_input_is_tolerated() {
    let g = Graph {
        direction: Direction::Down,
        options: Options::default(),
        nodes: vec![
            Node {
                width: f64::NAN,
                height: -4.0,
                cluster: Some(7),
            },
            Node {
                width: 30.0,
                height: 20.0,
                cluster: Some(1),
            },
        ],
        clusters: vec![
            Cluster {
                parent: Some(1),
                direction: None,
                padding: f64::INFINITY,
                title: (0.0, 0.0),
            },
            Cluster {
                parent: Some(0),
                direction: None,
                padding: 8.0,
                title: (0.0, 0.0),
            },
            Cluster {
                parent: Some(2),
                direction: None,
                padding: 8.0,
                title: (0.0, 0.0),
            },
        ],
        edges: vec![
            Edge {
                source: End::Node(9),
                target: End::Node(0),
                min_len: 1,
                label: None,
            },
            Edge {
                source: End::Node(1),
                target: End::Node(1),
                min_len: 0,
                label: Some((20.0, 10.0)),
            },
            Edge {
                source: End::Cluster(0),
                target: End::Node(1),
                min_len: u32::MAX,
                label: None,
            },
            Edge {
                source: End::Node(0),
                target: End::Node(1),
                min_len: u32::MAX,
                label: None,
            },
        ],
    };
    let p = layout(&g);
    assert_eq!(p.nodes.len(), 2);
    assert_eq!(p.clusters.len(), 3);
    assert_eq!(p.edges.len(), 4);
    assert_eq!(
        p.edges[1].points.len(),
        2,
        "a self-loop has two points beside its node"
    );
}

#[test]
fn large_graphs_finish() {
    // A long chain, a wide fan and many long edges: within a few seconds.
    let n = 20_000;
    let mut edges: Vec<Edge> = (1..n)
        .map(|i| Edge {
            source: End::Node(i - 1),
            target: End::Node(i),
            min_len: 1,
            label: None,
        })
        .collect();
    let mut state = 7u64;
    let mut next = |m: usize| {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (state >> 33) as usize % m
    };
    for _ in 0..n {
        let (a, b) = (next(n), next(n));
        edges.push(Edge {
            source: End::Node(a),
            target: End::Node(b),
            min_len: 1,
            label: None,
        });
    }
    let g = Graph {
        direction: Direction::Down,
        options: Options::default(),
        nodes: (0..n)
            .map(|i| Node {
                width: 40.0,
                height: 20.0,
                cluster: Some(i % 50),
            })
            .collect(),
        clusters: (0..50)
            .map(|_| Cluster {
                parent: None,
                direction: None,
                padding: 8.0,
                title: (0.0, 0.0),
            })
            .collect(),
        edges,
    };
    let started = std::time::Instant::now();
    let p = layout(&g);
    assert_eq!(p.nodes.len(), n);
    assert!(
        started.elapsed() < std::time::Duration::from_secs(20),
        "took {:?}",
        started.elapsed()
    );
}
