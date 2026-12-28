//! Scenes the judge makes itself, from a seed: every member the contract reads, in
//! its usual and its odd forms. Nothing here is copied from Excalidraw's files.
//!
//! Coordinates that take part in more than one sum (points, children of frames and
//! groups) are multiples of 1/8, so that their sums are exact in any order.

use serde_json::{json, Map, Value};

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x1234_5678_9abc_def1)
    }

    // Not an iterator: the stream has no end.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }

    /// True `percent` times in a hundred.
    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    pub fn pick<'a, T>(&mut self, of: &'a [T]) -> &'a T {
        &of[self.below(of.len())]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Profile {
    Shapes,
    Style,
    Text,
    Edges,
    Images,
    Frames,
    Order,
    Notes,
    Elements,
    Mixed,
}

struct Mix {
    /// Weights of rectangle, stickynote, ellipse, diamond, embed, text, line, arrow,
    /// freedraw, image.
    kinds: [usize; 10],
    most: usize,
    frames: usize,
    groups: usize,
    /// Percent of elements with an odd member (wrong type, above 1e9).
    odd: usize,
    /// Percent of elements with a colour not understood.
    bad_colour: usize,
    /// Percent of entries that are not kept (no id, deleted, duplicate, unknown).
    dropped: usize,
    decimals: bool,
    angle: usize,
    rich_labels: bool,
    extras: usize,
}

fn mix(p: Profile) -> Mix {
    let base = Mix {
        kinds: [4, 1, 3, 3, 1, 4, 2, 4, 1, 2],
        most: 9,
        frames: 0,
        groups: 0,
        odd: 4,
        bad_colour: 5,
        dropped: 4,
        decimals: false,
        angle: 25,
        rich_labels: false,
        extras: 30,
    };
    match p {
        Profile::Shapes => Mix {
            kinds: [6, 2, 4, 4, 3, 1, 0, 1, 0, 0],
            decimals: true,
            ..base
        },
        Profile::Style => Mix {
            kinds: [5, 1, 4, 4, 2, 2, 1, 2, 1, 1],
            bad_colour: 25,
            decimals: true,
            angle: 60,
            ..base
        },
        Profile::Text => Mix {
            kinds: [4, 1, 2, 2, 1, 12, 1, 4, 0, 0],
            rich_labels: true,
            ..base
        },
        Profile::Edges => Mix {
            kinds: [3, 0, 2, 1, 0, 2, 6, 8, 4, 1],
            angle: 50,
            ..base
        },
        Profile::Images => Mix {
            kinds: [1, 0, 1, 0, 0, 1, 0, 1, 0, 12],
            ..base
        },
        Profile::Frames => Mix {
            most: 12,
            frames: 3,
            groups: 3,
            ..base
        },
        Profile::Order => Mix {
            most: 14,
            frames: 2,
            groups: 2,
            extras: 70,
            ..base
        },
        Profile::Notes => Mix {
            kinds: [3, 0, 4, 1, 3, 3, 4, 2, 1, 4],
            bad_colour: 30,
            dropped: 25,
            ..base
        },
        Profile::Elements => Mix {
            odd: 45,
            dropped: 35,
            ..base
        },
        Profile::Mixed => Mix {
            most: 12,
            frames: 2,
            groups: 2,
            odd: 8,
            bad_colour: 8,
            dropped: 8,
            rich_labels: true,
            ..base
        },
    }
}

const GOOD: [&str; 12] = [
    "#1e1e1e",
    "#E03131",
    "#abc",
    "#ABCD",
    "#12345678",
    "#ffffff",
    "#0a0b0c",
    "#FfEeDd",
    "#2f9e44",
    "#fff0",
    "transparent",
    "transparent",
];
const BAD: [&str; 7] = [
    "red",
    "rgb(1,2,3)",
    "#12345",
    "",
    "#ggg",
    "hsl(0,0%,0%)",
    "#1234567",
];
const LABELS: [&str; 10] = [
    "Start",
    "two words",
    "",
    "Line one\nLine two",
    "x",
    "A longer label that would wrap in a narrow box",
    "caf\u{e9} \u{6f22}\u{5b57}",
    "42",
    "ok \u{1d11e}",
    "trailing space ",
];
const RICH: [&str; 14] = [
    "a & b",
    "<b>bold</b>",
    "1 < 2 > 0",
    "say \"hi\" and 'bye'",
    "one\r\ntwo",
    "one\rtwo",
    "tab\there",
    "bell\u{1}gone\u{1f}",
    "&amp; already",
    "\n",
    "a\n\nb",
    "r\u{200f}tl \u{202e}x \u{301}combining \u{200b}zero",
    "del\u{7f}c1\u{85}\u{9f}non\u{fffe}\u{ffff}end",
    "\u{fffd} kept",
];
const HEADS: [&str; 22] = [
    "arrow",
    "bar",
    "circle",
    "dot",
    "circle_outline",
    "triangle",
    "triangle_outline",
    "diamond",
    "diamond_outline",
    "cardinality_one",
    "crowfoot_one",
    "cardinality_many",
    "crowfoot_many",
    "cardinality_one_or_many",
    "crowfoot_one_or_many",
    "cardinality_exactly_one",
    "cardinality_zero_or_one",
    "cardinality_zero_or_many",
    "spike",
    "Arrow",
    "",
    "crowfoot_zero",
];
pub const GOOD_URLS: [&str; 5] = [
    "data:image/png;base64,iVBORw0KGgoAAAANSUhEUg==",
    "data:image/svg+xml;base64,PHN2Zy8+",
    "data:image/x-icon;base64,AAAB",
    "data:image/vnd.microsoft.icon;base64,AA==",
    "data:image/jpeg;base64,/9j/4AAQ+w==",
];
pub const BAD_URLS: [&str; 9] = [
    "data:text/plain;base64,QUJD",
    "data:image/png;base64,",
    "data:image/PNG;base64,AAAA",
    "data:image/png;charset=utf-8;base64,AAAA",
    "data:image/png;base64,AA AA",
    "data:image/png;base64,AA%3D",
    "https://example.org/picture.png",
    "data:image/png,AAAA",
    "data:image/;base64,AAAA",
];

struct Gen {
    rng: Rng,
    mix: Mix,
    n: usize,
}

impl Gen {
    fn id(&mut self) -> String {
        self.n += 1;
        let n = self.n;
        match self.rng.below(24) {
            0 => format!("a&b{n}"),
            1 => format!("q\"uote{n}"),
            2 => format!("<x{n}>"),
            3 => format!("\u{e9}\u{6f22}{n}"),
            4 => format!("with space {n}"),
            5 => format!("k;v={n}"),
            6 if self.rng.chance(50) => format!("ctl\u{1}{n}\u{7f}"),
            6 => format!("nl\n{n}\ttab"),
            7 if self.rng.chance(40) => format!("non\u{fffe}{n}\u{ffff}\u{85}"),
            _ => format!("e{n}"),
        }
    }

    /// A multiple of 1/8, or with `decimals` any short decimal.
    fn coord(&mut self, decimals: bool) -> f64 {
        let whole = self.rng.below(1400) as f64 - 400.0;
        match self.rng.below(10) {
            0..=5 => whole,
            6 | 7 => whole + self.rng.below(8) as f64 / 8.0,
            _ if decimals => whole + self.rng.below(1000) as f64 / 1000.0,
            _ => whole + 0.5,
        }
    }

    fn size(&mut self, decimals: bool) -> f64 {
        let whole = 1.0 + self.rng.below(360) as f64;
        match self.rng.below(12) {
            0..=6 => whole,
            7 | 8 => whole + self.rng.below(8) as f64 / 8.0,
            9 => 0.0,
            _ if decimals => whole + self.rng.below(1000) as f64 / 1000.0,
            _ => whole + 0.25,
        }
    }

    fn label(&mut self) -> String {
        if self.mix.rich_labels && self.rng.chance(45) {
            (*self.rng.pick(&RICH)).to_owned()
        } else {
            (*self.rng.pick(&LABELS)).to_owned()
        }
    }

    fn put<T: Clone + Into<Value>>(
        &mut self,
        m: &mut Map<String, Value>,
        key: &str,
        present: usize,
        of: &[T],
    ) {
        if self.rng.chance(present) {
            m.insert(key.to_owned(), self.rng.pick(of).clone().into());
        }
    }

    /// The members every element may have.
    fn common(
        &mut self,
        m: &mut Map<String, Value>,
        both_colours: bool,
        stroke: bool,
        sized: bool,
    ) {
        let decimals = self.mix.decimals && sized;
        if self.rng.chance(92) {
            m.insert("x".into(), self.coord(decimals).into());
        }
        if self.rng.chance(92) {
            m.insert("y".into(), self.coord(decimals).into());
        }
        if sized {
            if self.rng.chance(92) {
                m.insert("width".into(), self.size(decimals).into());
            }
            if self.rng.chance(92) {
                m.insert("height".into(), self.size(decimals).into());
            }
        }
        let angles = [
            json!(0.5),
            json!(1),
            json!(std::f64::consts::FRAC_PI_2),
            json!(std::f64::consts::PI),
            json!(3.5),
            json!(-0.5),
            json!(7),
            json!(std::f64::consts::TAU),
            json!(0),
            json!(2.25),
            json!(-4.125),
        ];
        let a = self.mix.angle;
        self.put(m, "angle", a, &angles);
        if self.rng.chance(70) {
            let _ = stroke;
            let c = if self.rng.chance(self.mix.bad_colour) {
                *self.rng.pick(&BAD)
            } else {
                *self.rng.pick(&GOOD[..10])
            };
            m.insert("strokeColor".into(), c.into());
        }
        if self.rng.chance(60) {
            let _ = both_colours;
            let c = if self.rng.chance(self.mix.bad_colour) {
                *self.rng.pick(&BAD)
            } else {
                *self.rng.pick(&GOOD)
            };
            m.insert("backgroundColor".into(), c.into());
        }
        self.put(
            m,
            "fillStyle",
            70,
            &[
                json!("hachure"),
                json!("cross-hatch"),
                json!("solid"),
                json!("zigzag"),
                json!("dots"),
                json!("solid"),
                json!("hachure"),
            ],
        );
        self.put(
            m,
            "strokeWidth",
            70,
            &[
                json!(1),
                json!(2),
                json!(4),
                json!(0.5),
                json!(1.25),
                json!(3.3),
                json!(0),
                json!(2.125),
            ],
        );
        self.put(
            m,
            "strokeStyle",
            60,
            &[
                json!("solid"),
                json!("dashed"),
                json!("dotted"),
                json!("wavy"),
                json!("dashed"),
            ],
        );
        self.put(
            m,
            "roughness",
            70,
            &[json!(0), json!(1), json!(2), json!(1.5)],
        );
        self.put(
            m,
            "opacity",
            50,
            &[
                json!(100),
                json!(0),
                json!(50),
                json!(37.5),
                json!(150),
                json!(-20),
                json!(99.5),
                json!(12.345),
                json!(62.125),
            ],
        );
        if self.rng.chance(self.mix.extras) {
            let seeds = [
                json!(self.rng.below(2_147_483_647)),
                json!(0),
                json!(1.5),
                json!("77"),
                Value::Null,
                json!(-3),
                json!(2_147_483_647u32),
                json!(self.rng.below(100_000)),
                json!(12.0),
                json!(1000.0),
                json!(1e15),
                json!(-4.0),
                json!(2.5),
                json!(3_000_000_000u64),
                json!(9_007_199_254_740_992u64),
                json!(9_007_199_254_740_993u64),
                json!(-9_007_199_254_740_993i64),
                json!(-9_007_199_254_740_992i64),
                json!(9_007_199_254_740_994u64),
                json!(-9_007_199_254_740_994i64),
                json!(9_007_199_254_740_992.0),
                json!(1e300),
                json!(true),
            ];
            self.put(m, "seed", 100, &seeds);
        }
        if self.rng.chance(self.mix.extras) {
            self.put(
                m,
                "link",
                100,
                &[
                    json!("https://example.org/a?b=1&c=2"),
                    json!("http://x.test"),
                    json!("mailto:a@b.test"),
                    json!("ftp://x.test/f"),
                    json!("example.org"),
                    json!("javascript:alert(1)"),
                    json!(""),
                    json!(5),
                    Value::Null,
                    json!("https://example.org/\"q\"<r>"),
                    json!("https://x.test/a\u{1}b\tc\u{fffe}d\u{9f}"),
                    json!("mailto:\n"),
                ],
            );
        }
        // Members the contract does not read.
        self.put(m, "locked", 20, &[json!(true), json!(false)]);
        self.put(m, "version", 30, &[json!(1), json!(42)]);
        self.put(m, "index", 20, &[json!("a0"), json!("b1V")]);
        self.put(m, "customData", 10, &[json!({"k": [1, 2, {"deep": true}]})]);
        self.put(
            m,
            "isDeleted",
            30,
            &[
                json!(false),
                json!(false),
                json!(0),
                json!("true"),
                Value::Null,
            ],
        );
        if self.rng.chance(self.mix.odd) {
            self.odd(m);
        }
    }

    /// One member of the wrong JSON type or above 1e9: it takes its default.
    fn odd(&mut self, m: &mut Map<String, Value>) {
        let (key, value) = match self.rng.below(22) {
            0 => ("x", json!("12")),
            1 => ("y", Value::Null),
            2 => ("width", json!(2e9)),
            3 => ("height", json!(-3.5e10)),
            4 => ("x", json!(1.5e9)),
            5 => ("angle", json!("1")),
            6 => ("angle", json!(1e12)),
            7 => ("strokeColor", json!(7)),
            8 => ("backgroundColor", json!(["#fff"])),
            9 => ("fillStyle", json!(3)),
            10 => ("strokeWidth", json!("4")),
            11 => ("strokeWidth", json!(1e10)),
            12 => ("strokeStyle", json!(false)),
            13 => ("roughness", json!("2")),
            14 => ("opacity", json!("50")),
            15 => ("opacity", Value::Null),
            16 => ("y", json!(true)),
            17 => ("width", json!({"v": 3})),
            18 => ("roughness", json!(5e9)),
            19 => ("opacity", json!(-2e9)),
            20 => ("x", json!(-1.0e9 - 1000.0)),
            _ => ("height", json!("tall")),
        };
        // An opacity above 1e9 in size takes the default, 100.
        m.insert(key.to_owned(), value);
    }

    fn roundness(&mut self, m: &mut Map<String, Value>) -> bool {
        match self.rng.below(20) {
            0..=6 => false,
            7 => {
                m.insert("roundness".into(), Value::Null);
                if self.rng.chance(50) {
                    m.insert("strokeSharpness".into(), json!("round"));
                }
                false
            }
            8 => {
                m.insert("roundness".into(), json!({"type": 1}));
                true
            }
            9 | 10 => {
                m.insert("roundness".into(), json!({"type": 2}));
                true
            }
            11 | 12 => {
                m.insert("roundness".into(), json!({"type": 3}));
                true
            }
            13 | 14 => {
                let v = self
                    .rng
                    .pick(&[
                        json!(4),
                        json!(8),
                        json!(10.5),
                        json!(50),
                        json!(-4),
                        json!(0),
                        json!("x"),
                        json!(3.125),
                        json!(100),
                    ])
                    .clone();
                m.insert("roundness".into(), json!({"type": 3, "value": v}));
                true
            }
            15 => {
                m.insert("roundness".into(), json!({}));
                true
            }
            16 => {
                m.insert("strokeSharpness".into(), json!("round"));
                true
            }
            17 => {
                m.insert("strokeSharpness".into(), json!("sharp"));
                false
            }
            18 => {
                m.insert("roundness".into(), json!("round"));
                let legacy = self.rng.chance(50);
                if legacy {
                    m.insert("strokeSharpness".into(), json!("round"));
                }
                legacy
            }
            _ => {
                m.insert("roundness".into(), json!({"type": 2, "value": 9}));
                true
            }
        }
    }

    fn shape(&mut self, kind: &str) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("id".into(), self.id().into());
        m.insert("type".into(), kind.into());
        self.common(&mut m, true, true, true);
        // A negative size, as a drag up or to the left leaves it.
        if self.rng.chance(12) {
            let key = if self.rng.chance(50) {
                "width"
            } else {
                "height"
            };
            if let Some(v) = m.get(key).and_then(Value::as_f64) {
                if v.abs() <= 1e9 {
                    m.insert(key.to_owned(), json!(-v));
                }
            }
        }
        self.roundness(&mut m);
        if kind == "ellipse" {
            self.put(
                &mut m,
                "arc",
                22,
                &[
                    json!({"start": 0, "end": 1.5}),
                    json!({}),
                    Value::Null,
                    json!(5),
                    json!({"start": 1}),
                ],
            );
        }
        if matches!(kind, "embeddable" | "iframe") && !m.contains_key("link") {
            self.put(
                &mut m,
                "link",
                70,
                &[
                    json!("https://example.org/embed?a=1&b=<2>"),
                    json!("https://video.test/watch"),
                    json!("not a url"),
                    json!(12),
                ],
            );
        }
        m
    }

    fn text(&mut self) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("id".into(), self.id().into());
        m.insert("type".into(), "text".into());
        self.common(&mut m, false, true, true);
        match self.rng.below(10) {
            0 => {}
            1 => {
                m.insert("text".into(), self.label().into());
            }
            2 => {
                m.insert("originalText".into(), self.label().into());
            }
            3 => {
                m.insert("text".into(), json!(5));
                m.insert("originalText".into(), self.label().into());
            }
            _ => {
                let original = self.label();
                let wrapped = if self.rng.chance(50) {
                    original.replacen(' ', "\n", 1)
                } else {
                    original.clone()
                };
                m.insert("text".into(), wrapped.into());
                m.insert("originalText".into(), original.into());
            }
        }
        self.put(
            &mut m,
            "fontSize",
            75,
            &[
                json!(20),
                json!(16),
                json!(28),
                json!(12.5),
                json!(36),
                json!("20"),
                json!(13.125),
            ],
        );
        self.put(
            &mut m,
            "fontFamily",
            80,
            &[
                json!(1),
                json!(2),
                json!(3),
                json!(4),
                json!(5),
                json!(6),
                json!(7),
                json!(8),
                json!(9),
                json!(10),
                json!(11),
                json!(0),
                json!("3"),
                Value::Null,
            ],
        );
        self.put(
            &mut m,
            "textAlign",
            70,
            &[
                json!("left"),
                json!("center"),
                json!("right"),
                json!("justify"),
                json!(5),
            ],
        );
        self.put(
            &mut m,
            "verticalAlign",
            70,
            &[
                json!("top"),
                json!("middle"),
                json!("bottom"),
                json!("baseline"),
            ],
        );
        self.put(
            &mut m,
            "autoResize",
            60,
            &[
                json!(true),
                json!(false),
                json!(false),
                json!("false"),
                Value::Null,
            ],
        );
        self.put(&mut m, "lineHeight", 40, &[json!(1.25)]);
        m
    }

    fn edge(&mut self, kind: &str) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("id".into(), self.id().into());
        m.insert("type".into(), kind.into());
        self.common(&mut m, false, true, false);
        // Sizes of an edge are not read; its background is read for the fill note.
        self.put(&mut m, "width", 50, &[json!(100), json!(0)]);
        m.remove("backgroundColor");
        self.put(
            &mut m,
            "backgroundColor",
            45,
            &[
                json!("transparent"),
                json!("transparent"),
                json!("#ffc9c9"),
                json!("#FFF"),
                json!("#0000"),
            ],
        );
        if self.rng.chance(self.mix.bad_colour) {
            m.insert("backgroundColor".into(), (*self.rng.pick(&BAD)).into());
        }
        let count = match self.rng.below(20) {
            0 => 0,
            1 | 2 => 1,
            3..=10 => 2,
            n => n - 8,
        };
        let mut points = Vec::new();
        for i in 0..count {
            if i == 0 && self.rng.chance(85) {
                points.push(json!([0, 0]));
            } else {
                let x = self.rng.below(4800) as f64 / 8.0 - 300.0;
                let y = self.rng.below(4800) as f64 / 8.0 - 300.0;
                points.push(json!([x, y]));
            }
            if self.rng.chance(6) {
                points.push(
                    self.rng
                        .pick(&[
                            json!("x"),
                            json!([1]),
                            json!([]),
                            Value::Null,
                            json!([1, "a"]),
                            json!({"x": 1, "y": 2}),
                            json!(7),
                            json!([1, 2, 3]),
                            json!([1e10, 0]),
                            json!([0, -2e9]),
                            json!([1, 2, Value::Null]),
                            json!([1_000_000_001, 1]),
                        ])
                        .clone(),
                );
            }
        }
        match self.rng.below(40) {
            0 => {}
            1 => {
                m.insert("points".into(), json!("none"));
            }
            2 => {
                m.insert("points".into(), json!({"0": [0, 0]}));
            }
            _ => {
                m.insert("points".into(), Value::Array(points));
            }
        }
        if kind == "freedraw" {
            self.put(&mut m, "pressures", 50, &[json!([0.5, 0.6])]);
            self.put(&mut m, "simulatePressure", 50, &[json!(true)]);
        } else {
            let mut heads: Vec<Value> = HEADS.iter().map(|h| json!(h)).collect();
            heads.push(Value::Null);
            heads.push(Value::Null);
            heads.push(json!(5));
            self.put(&mut m, "startArrowhead", 60, &heads);
            self.put(&mut m, "endArrowhead", 70, &heads);
            self.put(
                &mut m,
                "roundness",
                45,
                &[
                    json!({"type": 2}),
                    Value::Null,
                    json!({"type": 2}),
                    json!("round"),
                ],
            );
            self.put(
                &mut m,
                "elbowed",
                30,
                &[json!(true), json!(false), json!("true"), json!(true)],
            );
        }
        m
    }

    fn image(&mut self, files: &mut Map<String, Value>) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("id".into(), self.id().into());
        m.insert("type".into(), "image".into());
        self.common(&mut m, false, false, true);
        let file = format!("file{}", self.n);
        match self.rng.below(20) {
            0 => {}
            1 => {
                m.insert("fileId".into(), Value::Null);
            }
            2 => {
                m.insert("fileId".into(), "nowhere".into());
            }
            3 => {
                m.insert("fileId".into(), file.clone().into());
                files.insert(file, json!("not an object"));
            }
            4 => {
                m.insert("fileId".into(), file.clone().into());
                files.insert(file, json!({"mimeType": "image/png", "dataURL": 5}));
            }
            5..=8 => {
                m.insert("fileId".into(), file.clone().into());
                let url = *self.rng.pick(&BAD_URLS);
                files.insert(
                    file.clone(),
                    json!({"id": file, "mimeType": "image/png", "dataURL": url}),
                );
            }
            _ => {
                m.insert("fileId".into(), file.clone().into());
                let url = *self.rng.pick(&GOOD_URLS);
                files.insert(
                    file.clone(),
                    json!({"id": file, "mimeType": "image/png", "dataURL": url, "created": 1}),
                );
            }
        }
        self.put(
            &mut m,
            "scale",
            70,
            &[
                json!([1, 1]),
                json!([-1, 1]),
                json!([1, -1]),
                json!([-1, -1]),
                json!([-0.5, 2]),
                json!("x"),
                json!([1]),
                json!([Value::Null, -1]),
                json!([-1]),
            ],
        );
        self.put(&mut m, "crop", 35, &[json!({"x": 0, "y": 0, "width": 10, "height": 10, "naturalWidth": 20, "naturalHeight": 20}), Value::Null, json!(5), json!({})]);
        self.put(&mut m, "status", 50, &[json!("saved"), json!("pending")]);
        m
    }

    fn frame(&mut self) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("id".into(), self.id().into());
        let kind = if self.rng.chance(20) {
            "magicframe"
        } else {
            "frame"
        };
        m.insert("type".into(), kind.into());
        self.common(&mut m, false, false, true);
        self.put(
            &mut m,
            "name",
            70,
            &[
                json!("Frame 1"),
                json!("A & B <c>"),
                json!(5),
                json!(""),
                json!("multi\nline"),
                Value::Null,
                json!("Login flow"),
            ],
        );
        m
    }

    fn unknown(&mut self) -> Map<String, Value> {
        let mut m = Map::new();
        let id = match self.rng.below(8) {
            0 => {
                self.n += 1;
                format!("bad\u{1}id{}", self.n)
            }
            1 => {
                self.n += 1;
                format!("tab\tnl\n{}", self.n)
            }
            _ => self.id(),
        };
        m.insert("id".into(), id.into());
        let long = "x".repeat(60);
        let wide = "\u{e9}".repeat(50);
        let exactly = "t".repeat(40);
        let over = "u".repeat(41);
        let kinds = [
            json!("selection"),
            json!("triangle"),
            json!("Rectangle"),
            json!("rect"),
            json!(long),
            json!(wide),
            json!(exactly),
            json!(over),
            json!(5),
            Value::Null,
            json!(true),
            json!(["rectangle"]),
            json!("lasso"),
            json!(""),
            json!("ty\npe"),
            json!("ctl\u{1}\u{7f}x"),
            json!(format!("{}\t{}", "v".repeat(39), "w".repeat(5))),
            json!(format!("{}\t", "v".repeat(40))),
        ];
        self.put(&mut m, "type", 88, &kinds);
        self.put(&mut m, "x", 50, &[json!(1)]);
        m
    }
}

/// A scene from a seed.
pub fn scene(seed: u64, profile: Profile) -> Value {
    let mut g = Gen {
        rng: Rng::new(seed ^ ((profile as u64 + 1) << 40)),
        mix: mix(profile),
        n: 0,
    };
    let mut files = Map::new();
    let mut els: Vec<Map<String, Value>> = Vec::new();
    let frames = if g.mix.frames > 0 {
        g.rng.below(g.mix.frames + 1)
    } else {
        usize::from(g.rng.chance(6))
    };
    for _ in 0..frames {
        els.push(g.frame());
    }
    let count = 1 + g.rng.below(g.mix.most);
    let total: usize = g.mix.kinds.iter().sum();
    for _ in 0..count {
        let mut roll = g.rng.below(total);
        let mut kind = 0;
        for (i, w) in g.mix.kinds.iter().enumerate() {
            if roll < *w {
                kind = i;
                break;
            }
            roll -= w;
        }
        let m = match kind {
            0 => g.shape("rectangle"),
            1 => g.shape("stickynote"),
            2 => g.shape("ellipse"),
            3 => g.shape("diamond"),
            4 => {
                let kind = if g.rng.chance(50) {
                    "embeddable"
                } else {
                    "iframe"
                };
                g.shape(kind)
            }
            5 => g.text(),
            6 => g.edge("line"),
            7 => g.edge("arrow"),
            8 => g.edge("freedraw"),
            _ => g.image(&mut files),
        };
        els.push(m);
    }

    // References, once every id is known.
    let ids: Vec<String> = els
        .iter()
        .filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_owned))
        .collect();
    let frame_ids: Vec<String> = els
        .iter()
        .filter(|m| {
            matches!(
                m.get("type").and_then(Value::as_str),
                Some("frame" | "magicframe")
            )
        })
        .filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_owned))
        .collect();
    let group_names: Vec<String> = (0..if g.mix.groups > 0 {
        g.rng.below(g.mix.groups + 1)
    } else {
        usize::from(g.rng.chance(8))
    })
        .map(|i| format!("group{i}"))
        .collect();
    let grouped = !group_names.is_empty();
    let framed = !frame_ids.is_empty();
    for m in &mut els {
        let kind = m
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let other = |g: &mut Gen| -> Value {
            match g.rng.below(12) {
                0 => json!("nobody"),
                1 => json!(5),
                _ => json!(g.rng.pick(&ids).clone()),
            }
        };
        if kind == "text" {
            match g.rng.below(10) {
                0..=3 => {}
                4 => {
                    m.insert("containerId".into(), Value::Null);
                }
                _ => {
                    let c = other(&mut g);
                    m.insert("containerId".into(), c);
                }
            }
        }
        if matches!(kind.as_str(), "line" | "arrow" | "freedraw") {
            for key in ["startBinding", "endBinding"] {
                match g.rng.below(10) {
                    0..=3 => {}
                    4 => {
                        m.insert(key.into(), Value::Null);
                    }
                    5 => {
                        let v = g
                            .rng
                            .pick(&[
                                json!("x"),
                                json!({}),
                                json!({"elementId": Value::Null}),
                                json!(3),
                            ])
                            .clone();
                        m.insert(key.into(), v);
                    }
                    _ => {
                        let t = other(&mut g);
                        m.insert(
                            key.into(),
                            json!({"elementId": t, "focus": 0.1, "gap": 4, "fixedPoint": [0.5, 1]}),
                        );
                    }
                }
            }
        }
        if framed || g.rng.chance(5) {
            match g.rng.below(10) {
                0..=2 => {}
                3 => {
                    m.insert("frameId".into(), Value::Null);
                }
                4 => {
                    let t = other(&mut g);
                    m.insert("frameId".into(), t);
                }
                _ if framed => {
                    m.insert("frameId".into(), g.rng.pick(&frame_ids).clone().into());
                }
                _ => {}
            }
        }
        if grouped || g.rng.chance(5) {
            match g.rng.below(12) {
                0..=2 => {}
                3 => {
                    m.insert("groupIds".into(), json!([]));
                }
                4 => {
                    m.insert("groupIds".into(), json!("group0"));
                }
                5 => {
                    m.insert(
                        "groupIds".into(),
                        json!([format!("alone{}", g.rng.below(1000))]),
                    );
                }
                n if grouped => {
                    let outer = g.rng.pick(&group_names).clone();
                    if n < 9 {
                        m.insert("groupIds".into(), json!([outer]));
                    } else if n == 9 {
                        m.insert(
                            "groupIds".into(),
                            json!([format!("inner{}", g.rng.below(3)), outer]),
                        );
                    } else {
                        let inner = g.rng.pick(&group_names).clone();
                        m.insert(
                            "groupIds".into(),
                            json!([inner, format!("inner{}", g.rng.below(3)), outer]),
                        );
                    }
                }
                _ => {}
            }
        }
        // A grouped or framed element's place is a difference of sums: keep it exact.
        if m.contains_key("groupIds")
            || m.contains_key("frameId")
            || kind == "frame"
            || kind == "magicframe"
        {
            for key in ["x", "y", "width", "height"] {
                if let Some(v) = m.get(key).and_then(Value::as_f64) {
                    if v.abs() <= 1e9 {
                        m.insert(key.to_owned(), json!((v * 8.0).round() / 8.0));
                    }
                }
            }
        }
    }
    let mut elements: Vec<Value> = els.into_iter().map(Value::Object).collect();
    if g.rng.chance(70) {
        for i in (1..elements.len()).rev() {
            let j = g.rng.below(i + 1);
            elements.swap(i, j);
        }
    }
    // Entries that are not kept, put in anywhere.
    let mut k = 0;
    while k <= elements.len() {
        if g.rng.chance(g.mix.dropped) {
            let v: Value = match g.rng.below(14) {
                0 => json!(7),
                1 => json!("a string"),
                2 => Value::Null,
                3 => json!([{"id": "inside", "type": "rectangle"}]),
                4 => json!({"type": "rectangle", "x": 1}),
                5 => json!({"id": 12, "type": "rectangle"}),
                6 => json!({"id": Value::Null, "type": "ellipse", "isDeleted": true}),
                7 | 8 => {
                    // A deleted element, sometimes with the id of a kept one.
                    let id = if g.rng.chance(50) && !ids.is_empty() {
                        g.rng.pick(&ids).clone()
                    } else {
                        g.id()
                    };
                    json!({"id": id, "type": "rectangle", "isDeleted": true, "x": 5, "width": 10, "height": 10})
                }
                9 | 10 => {
                    // A second element with an id in use.
                    if ids.is_empty() {
                        json!(false)
                    } else {
                        let id = g.rng.pick(&ids).clone();
                        let kind = *g.rng.pick(&["rectangle", "text", "arrow", "nonsense"]);
                        json!({"id": id, "type": kind, "x": 1, "y": 2, "width": 30, "height": 40, "points": [[0, 0], [5, 5]]})
                    }
                }
                _ => Value::Object(g.unknown()),
            };
            elements.insert(k, v);
            k += 1;
        }
        k += 1;
    }

    let mut top = Map::new();
    match g.rng.below(6) {
        0 => {}
        1 => {
            top.insert("type".into(), "excalidraw/clipboard".into());
        }
        _ => {
            top.insert("type".into(), "excalidraw".into());
        }
    }
    if g.rng.chance(70) {
        top.insert("version".into(), json!(2));
        top.insert("source".into(), "https://diagrove.test/judge".into());
    }
    top.insert("elements".into(), Value::Array(elements));
    match g.rng.below(12) {
        0 => {}
        1 => {
            top.insert("appState".into(), Value::Null);
        }
        2 => {
            top.insert("appState".into(), json!({"gridSize": 20}));
        }
        n => {
            let colours = [
                json!("#ffffff"),
                json!("transparent"),
                json!("#abc"),
                json!("#AABBCCDD"),
                json!("red"),
                json!(5),
                json!("#F8F9FA"),
                json!("#1234"),
                json!(""),
            ];
            top.insert(
                "appState".into(),
                json!({"viewBackgroundColor": colours[n - 3].clone(), "gridSize": Value::Null}),
            );
        }
    }
    if !files.is_empty() || g.rng.chance(40) {
        top.insert("files".into(), Value::Object(files));
    } else if g.rng.chance(10) {
        top.insert("files".into(), json!([]));
    }
    Value::Object(top)
}
