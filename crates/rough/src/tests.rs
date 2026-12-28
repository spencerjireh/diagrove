//! The port against the original. `cases.txt` lists inputs; `expected.txt` holds
//! what rough.js 4.6.6 (the build draw.io bundles) made of them, written by a
//! script that ran it under node: per set its kind, the number of operations, the
//! sum of every number, and the first and last eight numbers.

use super::*;

fn options(spec: &str) -> Options {
    let mut o = Options::default();
    for kv in spec.split(',') {
        let (k, v) = kv.split_once('=').expect("key=value");
        let num = || v.parse::<f64>().expect("number");
        let flag = v == "1";
        match k {
            "seed" => o.seed = v.parse().expect("seed"),
            "fill" => o.fill = flag,
            "stroke" => o.stroke = flag,
            "fillStyle" => o.fill_style = FillStyle::from_name(v),
            "preserveVertices" => o.preserve_vertices = flag,
            "disableMultiStroke" => o.disable_multi_stroke = flag,
            "disableMultiStrokeFill" => o.disable_multi_stroke_fill = flag,
            "roughness" => o.roughness = num(),
            "bowing" => o.bowing = num(),
            "strokeWidth" => o.stroke_width = num(),
            "curveFitting" => o.curve_fitting = num(),
            "fillWeight" => o.fill_weight = num(),
            "hachureAngle" => o.hachure_angle = num(),
            "hachureGap" => o.hachure_gap = num(),
            "dashOffset" => o.dash_offset = num(),
            "dashGap" => o.dash_gap = num(),
            "zigzagOffset" => o.zigzag_offset = num(),
            "simplification" => o.simplification = Some(num()),
            other => panic!("unknown option {other}"),
        }
    }
    o
}

fn run(shape: &str, o: &Options) -> Vec<OpSet> {
    let mut words = shape.split_whitespace();
    let kind = words.next().expect("shape");
    if kind == "path" {
        let mut segs = Vec::new();
        let words: Vec<&str> = words.collect();
        let mut i = 0;
        let n = |i: usize| words[i].parse::<f64>().expect("number");
        while i < words.len() {
            match words[i] {
                "M" => {
                    segs.push(Seg::Move(n(i + 1), n(i + 2)));
                    i += 3;
                }
                "L" => {
                    segs.push(Seg::Line(n(i + 1), n(i + 2)));
                    i += 3;
                }
                "Q" => {
                    segs.push(Seg::Quad(n(i + 1), n(i + 2), n(i + 3), n(i + 4)));
                    i += 5;
                }
                "C" => {
                    segs.push(Seg::Cubic(
                        n(i + 1),
                        n(i + 2),
                        n(i + 3),
                        n(i + 4),
                        n(i + 5),
                        n(i + 6),
                    ));
                    i += 7;
                }
                "Z" => {
                    segs.push(Seg::Close);
                    i += 1;
                }
                other => panic!("unknown segment {other}"),
            }
        }
        return path(&segs, o);
    }
    let v: Vec<f64> = words.map(|w| w.parse().expect("number")).collect();
    let points = || -> Vec<[f64; 2]> { v.chunks(2).map(|c| [c[0], c[1]]).collect() };
    match kind {
        "rect" => rectangle(v[0], v[1], v[2], v[3], o),
        "ellipse" => ellipse(v[0], v[1], v[2], v[3], o),
        "line" => line(v[0], v[1], v[2], v[3], o),
        "polygon" => polygon(&points(), o),
        "linear" => linear_path(&points(), o),
        other => panic!("unknown shape {other}"),
    }
}

fn numbers(set: &OpSet) -> Vec<f64> {
    let mut all = Vec::new();
    for op in &set.ops {
        match op {
            Op::Move(d) | Op::LineTo(d) => all.extend_from_slice(d),
            Op::CurveTo(d) => all.extend_from_slice(d),
        }
    }
    all
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-7 * (1.0 + a.abs().max(b.abs()))
}

#[test]
fn matches_the_original_generator() {
    let mut expected: Vec<(&str, Vec<&str>)> = Vec::new();
    for l in include_str!("expected.txt").lines() {
        if let Some(name) = l.strip_prefix("case ") {
            expected.push((name, Vec::new()));
        } else if l.starts_with("set ") {
            expected.last_mut().expect("case first").1.push(l);
        }
    }
    let mut cases = 0;
    for l in include_str!("cases.txt").lines() {
        if l.trim().is_empty() || l.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = l.split('|').map(str::trim).collect();
        let (name, shape, spec) = (parts[0], parts[1], parts[2]);
        let (_, want) = expected
            .iter()
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("no expected values for {name}"));
        let got = run(shape, &options(spec));
        assert_eq!(got.len(), want.len(), "{name}: number of sets");
        for (set, line) in got.iter().zip(want) {
            let w: Vec<&str> = line.split(' ').collect();
            let kind = match set.kind {
                SetKind::Path => "path",
                SetKind::FillPath => "fillPath",
                SetKind::FillSketch => "fillSketch",
            };
            assert_eq!(kind, w[1], "{name}: kind");
            assert_eq!(set.ops.len().to_string(), w[2], "{name}: {kind} op count");
            let all = numbers(set);
            let sum: f64 = all.iter().sum();
            let want_sum: f64 = w[3].parse().expect("sum");
            assert!(
                close(sum, want_sum),
                "{name}: {kind} sum {sum} != {want_sum}"
            );
            let want_ends: Vec<f64> = w[4..].iter().map(|v| v.parse().expect("num")).collect();
            let head: Vec<f64> = all.iter().take(8).copied().collect();
            let tail: Vec<f64> = all[all.len().saturating_sub(8)..].to_vec();
            let got_ends: Vec<f64> = head.into_iter().chain(tail).collect();
            assert_eq!(got_ends.len(), want_ends.len(), "{name}: {kind} numbers");
            for (g, e) in got_ends.iter().zip(&want_ends) {
                assert!(close(*g, *e), "{name}: {kind} {g} != {e}");
            }
        }
        cases += 1;
    }
    assert_eq!(cases, expected.len());
}

#[test]
fn same_input_same_output() {
    let o = Options {
        seed: 4711,
        fill: true,
        ..Options::default()
    };
    assert_eq!(
        rectangle(0.0, 0.0, 80.0, 40.0, &o),
        rectangle(0.0, 0.0, 80.0, 40.0, &o)
    );
    let other = Options { seed: 4712, ..o };
    assert_ne!(
        rectangle(
            0.0,
            0.0,
            80.0,
            40.0,
            &Options {
                seed: 4711,
                ..other.clone()
            }
        ),
        rectangle(0.0, 0.0, 80.0, 40.0, &other)
    );
}

#[test]
fn seed_zero_is_still_deterministic() {
    let o = Options::default();
    assert_eq!(
        line(0.0, 0.0, 10.0, 10.0, &o),
        line(0.0, 0.0, 10.0, 10.0, &o)
    );
}

#[test]
fn hostile_numbers_end() {
    let o = Options {
        seed: 1,
        fill: true,
        hachure_gap: 0.0,
        dash_gap: 0.0,
        dash_offset: 0.0,
        fill_style: FillStyle::Dashed,
        ..Options::default()
    };
    // Would loop forever in the original (no dash advances).
    let _ = rectangle(0.0, 0.0, 50.0, 50.0, &o);
    assert!(rectangle(f64::NAN, 0.0, 50.0, 50.0, &o).is_empty());
    assert!(ellipse(0.0, 0.0, f64::INFINITY, 50.0, &o).is_empty());
    assert!(path(&[Seg::Move(0.0, 0.0), Seg::Line(f64::NAN, 1.0)], &o).is_empty());
    let zz = Options {
        fill_style: FillStyle::ZigzagLine,
        zigzag_offset: 0.0,
        ..o
    };
    let _ = rectangle(0.0, 0.0, 50.0, 50.0, &zz);
}
