//! The shared workload for the DM1 CRDT comparison: one deterministic 5,000-element
//! diagram and deterministic operation streams, so every library does the same work.

/// xorshift64*: deterministic, no dependencies.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.max(1))
    }
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn coord(&mut self) -> f64 {
        (self.next() % 400_000) as f64 / 100.0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Elem {
    pub id: String,
    /// `None` only for the root.
    pub parent: Option<String>,
    /// 0 structural (root, layer), 1 shape, 2 edge.
    pub kind: u8,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub style: String,
    pub label: String,
    pub source: Option<String>,
    pub target: Option<String>,
    /// Edge waypoints, flattened x,y pairs.
    pub points: Vec<f64>,
    pub passthrough: Vec<(String, String)>,
}

pub const SHAPES: usize = 3000;
pub const EDGES: usize = 2000;
pub const CONTAINERS: usize = 250;

/// Root `0`, layer `1`, 3,000 shapes (the first 250 are containers, each holding 8 of
/// the others), 2,000 edges. Elements are in z-order.
pub fn diagram() -> Vec<Elem> {
    let mut rng = Rng::new(7);
    let mut out = Vec::with_capacity(SHAPES + EDGES + 2);
    let blank = |id: &str, parent: Option<&str>, kind: u8| Elem {
        id: id.to_owned(),
        parent: parent.map(str::to_owned),
        kind,
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
        style: String::new(),
        label: String::new(),
        source: None,
        target: None,
        points: Vec::new(),
        passthrough: Vec::new(),
    };
    out.push(blank("0", None, 0));
    out.push(blank("1", Some("0"), 0));
    for i in 0..SHAPES {
        let parent = if i >= CONTAINERS && i < CONTAINERS + CONTAINERS * 8 {
            format!("s{}", (i - CONTAINERS) / 8)
        } else {
            "1".to_owned()
        };
        let mut e = blank(&format!("s{i}"), Some(&parent), 1);
        e.x = rng.coord();
        e.y = rng.coord();
        e.w = 120.0;
        e.h = 60.0;
        e.style = format!(
            "rounded=1;whiteSpace=wrap;html=1;fillColor=#{:06x};strokeColor=#6c8ebf;",
            rng.next() & 0xff_ffff
        );
        e.label = format!("Shape {i} text");
        e.passthrough = vec![("diagrove:x".to_owned(), "1".to_owned())];
        out.push(e);
    }
    for i in 0..EDGES {
        let mut e = blank(&format!("e{i}"), Some("1"), 2);
        e.style = "edgeStyle=orthogonalEdgeStyle;rounded=0;orthogonalLoop=1;jettySize=auto;html=1;endArrow=block;".to_owned();
        e.source = Some(format!("s{}", rng.below(SHAPES)));
        e.target = Some(format!("s{}", rng.below(SHAPES)));
        e.points = vec![rng.coord(), rng.coord(), rng.coord(), rng.coord()];
        if i % 5 == 0 {
            e.label = format!("edge {i}");
        }
        out.push(e);
    }
    out
}

#[derive(Clone, Debug)]
pub enum Op {
    /// Set x and y of a shape (60%).
    Move { id: String, x: f64, y: f64 },
    /// Set one style key (15%). Libraries store the style as they would in the product.
    Style { id: String, key: &'static str, value: String },
    /// Insert one character into a label at a character index, clamped to its length (10%).
    Type { id: String, at: usize, ch: char },
    /// Move a non-container shape under a container or the layer (5%).
    Reparent { id: String, parent: String },
    /// Create a shape under the layer, on top (5%).
    Create { id: String, x: f64, y: f64 },
    /// Delete a shape created by this stream (5%); never one from the base diagram, so
    /// concurrent streams stay independent of each other's deletes.
    Delete { id: String },
}

/// `n` operations for one replica. `tag` makes created IDs unique per replica.
pub fn ops(seed: u64, tag: &str, n: usize) -> Vec<Op> {
    let mut rng = Rng::new(seed);
    let mut created: Vec<String> = Vec::new();
    let mut out = Vec::with_capacity(n);
    let leaf = |rng: &mut Rng| format!("s{}", CONTAINERS + rng.below(SHAPES - CONTAINERS));
    for i in 0..n {
        let roll = rng.below(100);
        let op = if roll < 60 {
            Op::Move { id: format!("s{}", rng.below(SHAPES)), x: rng.coord(), y: rng.coord() }
        } else if roll < 75 {
            let key = ["fillColor", "strokeColor", "strokeWidth", "opacity"][rng.below(4)];
            Op::Style { id: format!("s{}", rng.below(SHAPES)), key, value: format!("#{:06x}", rng.next() & 0xff_ffff) }
        } else if roll < 85 {
            Op::Type { id: format!("s{}", rng.below(SHAPES)), at: rng.below(12), ch: (b'a' + rng.below(26) as u8) as char }
        } else if roll < 90 {
            let parent = if rng.below(4) == 0 { "1".to_owned() } else { format!("s{}", rng.below(CONTAINERS)) };
            Op::Reparent { id: leaf(&mut rng), parent }
        } else if roll < 95 || created.is_empty() {
            let id = format!("n{tag}-{i}");
            created.push(id.clone());
            Op::Create { id, x: rng.coord(), y: rng.coord() }
        } else {
            let at = rng.below(created.len());
            Op::Delete { id: created.swap_remove(at) }
        };
        out.push(op);
    }
    out
}

pub fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

/// Runs `f` `runs` times and returns the median wall time in milliseconds.
pub fn time_ms<T>(runs: usize, mut f: impl FnMut() -> T) -> (f64, T) {
    let mut times = Vec::new();
    let mut last = None;
    for _ in 0..runs {
        let t = std::time::Instant::now();
        let r = f();
        times.push(t.elapsed().as_secs_f64() * 1e3);
        last = Some(r);
    }
    (median(times), last.unwrap())
}
