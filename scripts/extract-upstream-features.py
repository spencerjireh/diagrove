#!/usr/bin/env python3
"""Extracts the names of draw.io features defined in upstream code into
eval/features.tsv (tracker M0-14).

    scripts/extract-upstream-features.py <path to a jgraph/drawio clone> [--check]

The clone is read in place and must be at the commit pinned in
docs/specs/01-licensing.md; it lives outside this repository and nothing is copied
from it except names. Names are identifiers needed for compatibility: shape names,
style keys, edge style names, perimeter names and arrow marker names. No code and
no stencil data is read into the output, and stencil libraries are not enumerated;
only their number is printed, for eval/README.md.

Output, tab-separated with the header `kind name source`:

  shape       first argument of mxCellRenderer.registerShape(...) in mxgraph/src and
              js/grapheditor/Shapes.js
  style-key   values of the mxConstants.STYLE_* constants, plus literal keys read
              from a style in js/grapheditor/Graph.js and Shapes.js through
              mxUtils.getValue / getNumber / getColor or style['key']
  edge-style  names registered with mxStyleRegistry.putValue(name, mxEdgeStyle.X)
  perimeter   names registered with mxStyleRegistry.putValue(name, mxPerimeter.X)
  marker      names registered with mxMarker.addMarker(name, ...)

`source` is the upstream file, relative to src/main/webapp/, where the name is
registered or defined; several files are joined with a comma. Rows are sorted by
kind, then name. With --check the file is not written; the script fails if the
committed file differs from what it would write.

A sparse clone is enough:

    git clone --filter=blob:none --no-checkout https://github.com/jgraph/drawio.git
    git -C drawio sparse-checkout set --no-cone 'src/main/webapp/js/grapheditor/*.js' \\
        'src/main/webapp/js/diagramly/*.js' 'src/main/webapp/mxgraph/src/**' \\
        'src/main/webapp/shapes/**'
    git -C drawio checkout 9d42d1cbb3b3043971f8fbebf5b2e932db154897
"""

import re
import subprocess
import sys
from pathlib import Path

PINNED_COMMIT = "9d42d1cbb3b3043971f8fbebf5b2e932db154897"
REPO = Path(__file__).resolve().parent.parent
OUTPUT = REPO / "eval" / "features.tsv"
HEADER = "kind\tname\tsource"

NAME = r"[A-Za-z0-9_.\-]+"
LITERAL = r"""['"](""" + NAME + r""")['"]"""


def code_lines(path):
    """Lines of a JavaScript file with comments removed (block and line comments)."""
    text = path.read_text(encoding="utf-8", errors="replace")
    text = re.sub(r"/\*.*?\*/", lambda m: "\n" * m.group(0).count("\n"), text, flags=re.S)
    out = []
    for line in text.split("\n"):
        # A `//` outside a string literal starts a comment. Names never contain
        # slashes, so cutting at the first `//` that is not preceded by a colon
        # (as in a URL) is enough for the patterns below.
        cut = re.search(r"(?<!:)//", line)
        out.append(line[: cut.start()] if cut else line)
    return out


class Extractor:
    def __init__(self, root):
        self.web = root / "src" / "main" / "webapp"
        self.rows = {}  # (kind, name) -> set of sources
        self.constants = {}  # mxConstants member -> string value
        self.unresolved = []

    def rel(self, path):
        return path.relative_to(self.web).as_posix()

    def add(self, kind, name, path):
        self.rows.setdefault((kind, name), set()).add(self.rel(path))

    def load_constants(self):
        path = self.web / "mxgraph/src/util/mxConstants.js"
        for line in code_lines(path):
            m = re.match(r"\s*([A-Z][A-Z0-9_]*)\s*:\s*" + LITERAL + r"\s*,?\s*$", line)
            if m:
                self.constants[m.group(1)] = m.group(2)
        for key, value in self.constants.items():
            if key.startswith("STYLE_"):
                self.add("style-key", value, path)

    def resolve(self, expr, path, lines):
        """The string a registration argument evaluates to, or None."""
        expr = expr.strip()
        m = re.fullmatch(LITERAL, expr)
        if m:
            return m.group(1)
        m = re.fullmatch(r"mxConstants\.([A-Z0-9_]+)", expr)
        if m:
            return self.constants.get(m.group(1))
        # Foo.prototype.cst.BAR, with `Foo.prototype.cst = {BAR : 'name', ...}` in
        # the same file.
        m = re.fullmatch(r"(\w+)\.prototype\.cst\.(\w+)", expr)
        if m:
            table = re.compile(re.escape(m.group(1)) + r"\.prototype\.cst\s*=\s*\{")
            for i, line in enumerate(lines):
                if table.search(line):
                    body = " ".join(lines[i : i + 40])
                    body = body[body.index("{") : body.index("}") + 1 if "}" in body else None]
                    hit = re.search(r"\b" + re.escape(m.group(2)) + r"\s*:\s*" + LITERAL, body)
                    if hit:
                        return hit.group(1)
        return None

    def registrations(self, path):
        lines = code_lines(path)
        for number, line in enumerate(lines, 1):
            for m in re.finditer(r"mxCellRenderer\.registerShape\(\s*([^,]+),", line):
                self.record("shape", m.group(1), path, lines, number)
            for m in re.finditer(r"mxMarker\.addMarker\(\s*([^,]+),", line):
                self.record("marker", m.group(1), path, lines, number)
            for m in re.finditer(
                r"mxStyleRegistry\.putValue\(\s*([^,]+),\s*mx(EdgeStyle|Perimeter)\.", line
            ):
                kind = "edge-style" if m.group(2) == "EdgeStyle" else "perimeter"
                self.record(kind, m.group(1), path, lines, number)

    def record(self, kind, expr, path, lines, number):
        name = self.resolve(expr, path, lines)
        if name is None:
            # The definitions of the registration functions themselves take a
            # parameter, not a name.
            if expr.strip() in ("key", "name", "type"):
                return
            self.unresolved.append(f"{self.rel(path)}:{number}: {kind} {expr.strip()}")
        else:
            self.add(kind, name, path)

    def literal_style_keys(self, path):
        style_expr = r"[\w.\[\]]*(?:style|Style|sty)"
        patterns = [
            # mxUtils.getValue(this.style, 'key', ...) and getNumber / getColor.
            re.compile(
                r"mxUtils\.(?:getValue|getNumber|getColor)\(\s*" + style_expr + r"\s*,\s*" + LITERAL
            ),
            # style['key'] and state.style['key'].
            re.compile(style_expr + r"\[\s*" + LITERAL + r"\s*\]"),
        ]
        for line in code_lines(path):
            for pattern in patterns:
                for m in pattern.finditer(line):
                    self.add("style-key", m.group(1), path)

    def run(self):
        self.load_constants()
        for path in sorted((self.web / "mxgraph/src").rglob("*.js")):
            self.registrations(path)
        for name in ("Shapes.js", "Graph.js"):
            path = self.web / "js/grapheditor" / name
            self.registrations(path)
            self.literal_style_keys(path)

    def tsv(self):
        lines = [HEADER]
        for (kind, name), sources in sorted(self.rows.items()):
            lines.append(f"{kind}\t{name}\t{','.join(sorted(sources))}")
        return "\n".join(lines) + "\n"

    def stencil_counts(self):
        """Counts only: library keys registered in code, the stencil XML files they
        name, and shapes registered by the shape code under shapes/."""
        editor = self.web / "js/diagramly/Editor.js"
        keys, files = set(), set()
        if editor.exists():
            for line in code_lines(editor):
                m = re.search(r"mxStencilRegistry\.libraries\[" + LITERAL + r"\]", line)
                if m:
                    keys.add(m.group(1))
                    files.update(re.findall(r"STENCIL_PATH\s*\+\s*'([^']+\.xml)'", line))
        code_shapes = 0
        for path in sorted((self.web / "shapes").rglob("*.js")):
            for line in code_lines(path):
                code_shapes += len(re.findall(r"mxCellRenderer\.registerShape\(", line))
        return len(keys), len(files), code_shapes


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    flags = {a for a in sys.argv[1:] if a.startswith("--")}
    if len(args) != 1 or flags - {"--check", "--any-commit"}:
        print(__doc__, file=sys.stderr)
        return 2
    root = Path(args[0]).resolve()
    if REPO in root.parents or root == REPO:
        print("the upstream clone must be outside this repository", file=sys.stderr)
        return 2
    head = subprocess.run(
        ["git", "-C", str(root), "rev-parse", "HEAD"], capture_output=True, text=True
    ).stdout.strip()
    if head != PINNED_COMMIT and "--any-commit" not in flags:
        print(
            f"clone is at {head or 'an unknown commit'}, expected {PINNED_COMMIT}\n"
            "(pass --any-commit to extract anyway; do not commit that output)",
            file=sys.stderr,
        )
        return 2

    ex = Extractor(root)
    ex.run()
    text = ex.tsv()

    counts = {}
    for kind, _ in ex.rows:
        counts[kind] = counts.get(kind, 0) + 1
    print(f"upstream commit {head}")
    for kind in ("shape", "style-key", "edge-style", "perimeter", "marker"):
        print(f"{kind}\t{counts.get(kind, 0)}")
    keys, files, code_shapes = ex.stencil_counts()
    print(f"stencil library keys registered in js/diagramly/Editor.js\t{keys}")
    print(f"stencil XML files those keys name\t{files}")
    print(f"registerShape calls in shapes/**/*.js (library shape code, not listed)\t{code_shapes}")
    for line in ex.unresolved:
        print(f"unresolved: {line}", file=sys.stderr)

    if "--check" in flags:
        if not OUTPUT.exists() or OUTPUT.read_text(encoding="utf-8") != text:
            print(f"{OUTPUT.relative_to(REPO)} is out of date", file=sys.stderr)
            return 1
        print(f"{OUTPUT.relative_to(REPO)} is up to date")
    else:
        OUTPUT.parent.mkdir(parents=True, exist_ok=True)
        OUTPUT.write_text(text, encoding="utf-8")
        print(f"wrote {len(ex.rows)} rows to {OUTPUT.relative_to(REPO)}")
    return 1 if ex.unresolved else 0


if __name__ == "__main__":
    sys.exit(main())
