#!/usr/bin/env python3
"""Counts how many of the upstream features in eval/features.tsv the renderer
handles, read mechanically from the Rust source.

    scripts/feature-coverage.py            totals per kind
    scripts/feature-coverage.py --list     also list the handled names
    scripts/feature-coverage.py --tsv      one row per feature: kind, name, handled (1/0)

"Handled" means the name is recognised by the code that selects behaviour; it does
not mean the feature renders with parity (the parity corpus measures that):

  shape       string literals in `ShapeKind::from_style` (crates/shapes) on arms of
              the `shape=` match that do not produce `ShapeKind::Unknown`. `label`
              maps to a plain rectangle there, so one of the counted names is only
              partly drawn. Edges are drawn without `shape=connector` being
              named, so `connector` is not counted although plain edges work.
  edge-style  string literals in `EdgeStyle::from_style` (crates/routing)
  perimeter   string literals in `Perimeter::from_style` (crates/routing), plus
              `centerPerimeter`, which the scene handles by name
  marker      string literals in `marker::is_supported` (crates/routing)
  style-key   APPROXIMATE, given as a range. Lower figure: keys passed as a literal
              to a style getter (`.get("k")`, `.f64`, `.f64_or`, `.flag`, `.color`)
              in the non-test code of crates/scene, shapes, routing or text; this
              misses keys handed to helper functions. Upper figure (the `handled`
              column): keys that appear as any string literal there; this also
              counts words that are values elsewhere (`left`, `top`, `line`).
              Either way it shows a key is read, not that every value of it is
              honoured, and a key read only to report "not rendered yet" (shadow,
              sketch, glass, gradientColor) is counted too.
"""

import re
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
KINDS = ("shape", "style-key", "edge-style", "perimeter", "marker")


def non_test(path):
    text = path.read_text(encoding="utf-8")
    cut = text.find("#[cfg(test)]")
    return text if cut < 0 else text[:cut]


def function_body(text, signature):
    start = text.index(signature)
    depth, i = 0, text.index("{", start)
    for j in range(i, len(text)):
        if text[j] == "{":
            depth += 1
        elif text[j] == "}":
            depth -= 1
            if depth == 0:
                return text[i : j + 1]
    raise ValueError(signature)


def literals(text):
    return set(re.findall(r'"([A-Za-z0-9_.\-]+)"', text))


def handled_sets():
    shapes_src = non_test(REPO / "crates/shapes/src/lib.rs")
    body = function_body(shapes_src, "pub fn from_style(style: &Style) -> ShapeKind")
    # Only the `shape=` match, which ends where the token loop begins.
    shape_match = body[: body.index("for token in")]
    shapes = set()
    for arm in re.finditer(r"((?:\"[^\"]+\"\s*\|?\s*)+)=>\s*ShapeKind::(\w+)", shape_match):
        if arm.group(2) != "Unknown":
            shapes |= literals(arm.group(1))

    edge_src = non_test(REPO / "crates/routing/src/edge_style.rs")
    edge_styles = literals(function_body(edge_src, "pub fn from_style(name: &str) -> Option<EdgeStyle>"))

    perimeter_src = non_test(REPO / "crates/routing/src/perimeter.rs")
    perimeters = literals(
        function_body(perimeter_src, "pub fn from_style(name: &str) -> Option<Perimeter>")
    )
    scene_src = non_test(REPO / "crates/scene/src/lib.rs")
    if '"centerPerimeter"' in scene_src:
        perimeters.add("centerPerimeter")

    marker_src = non_test(REPO / "crates/routing/src/marker.rs")
    markers = literals(function_body(marker_src, "pub fn is_supported(kind: &str) -> bool"))

    keys, getter_keys = set(), set()
    getter = re.compile(r'\.(?:get|f64|f64_or|flag|color)\(\s*"([A-Za-z0-9_.\-]+)"')
    for crate in ("scene", "shapes", "routing", "text"):
        for path in sorted((REPO / "crates" / crate / "src").glob("*.rs")):
            keys |= literals(non_test(path))
            getter_keys |= set(getter.findall(non_test(path)))

    return {
        "shape": shapes,
        "edge-style": edge_styles,
        "perimeter": perimeters,
        "marker": markers,
        "style-key": keys,
        "style-key-getters": getter_keys,
    }


def main():
    flags = set(sys.argv[1:])
    if flags - {"--list", "--tsv"}:
        print(__doc__, file=sys.stderr)
        return 2
    rows = []
    lines = (REPO / "eval/features.tsv").read_text(encoding="utf-8").splitlines()
    assert lines[0] == "kind\tname\tsource", "unexpected header in eval/features.tsv"
    for line in lines[1:]:
        kind, name, _source = line.split("\t")
        rows.append((kind, name))
    handled = handled_sets()

    if "--tsv" in flags:
        print("kind\tname\thandled")
        for kind, name in rows:
            print(f"{kind}\t{name}\t{int(name in handled[kind])}")
        return 0

    print("kind\tupstream\thandled\tnote")
    for kind in KINDS:
        names = [n for k, n in rows if k == kind]
        hit = [n for n in names if n in handled[kind]]
        note = ""
        if kind == "style-key":
            low = len([n for n in names if n in handled["style-key-getters"]])
            note = f"approximate: {low} read through a style getter, {len(hit)} appear as a literal"
        print(f"{kind}\t{len(names)}\t{len(hit)}\t{note}")
        if "--list" in flags:
            print("  " + " ".join(hit))
        # Names the renderer recognises that upstream does not register would be a
        # sign of a typo or of a name from outside the extracted files.
        if kind != "style-key":
            extra = sorted(handled[kind] - set(names))
            if extra:
                print(f"  recognised by the renderer but not in the inventory: {' '.join(extra)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
