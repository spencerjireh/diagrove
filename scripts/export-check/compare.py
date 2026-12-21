#!/usr/bin/env python3
"""Compares the diagrams of two files as draw.io wrote them.

Usage: compare.py [--ignore-page-ids] <a.xml> <b.xml>

Exit 0 when both files hold the same pages in the same order with the same
name, the same ID (unless --ignore-page-ids) and the same model: element
names, every attribute (in any order), text and children. Whitespace-only text
between elements is ignored. Attributes of <mxfile> are not compared: they
record how the file was written (host, scale, border, version), not the
diagram. Prints the first difference otherwise.
"""

import sys
import xml.etree.ElementTree as ET


def canon(el):
    text = (el.text or "").strip()
    return (el.tag, tuple(sorted(el.attrib.items())), text, tuple(canon(c) for c in el))


def pages(path):
    root = ET.parse(path).getroot()
    if root.tag != "mxfile":
        raise SystemExit(f"{path}: root is <{root.tag}>, not <mxfile>")
    out = []
    for d in root.findall("diagram"):
        models = d.findall("mxGraphModel")
        if len(models) != 1:
            raise SystemExit(f"{path}: page {d.get('name')!r} is not one inline model")
        out.append((d.get("name"), d.get("id"), canon(models[0])))
    return out


def first_difference(a, b, where="mxGraphModel"):
    if a[0] != b[0]:
        return f"{where}: element <{a[0]}> vs <{b[0]}>"
    if a[1] != b[1]:
        da, db = dict(a[1]), dict(b[1])
        keys = sorted(set(da) | set(db))
        diff = [k for k in keys if da.get(k) != db.get(k)]
        return f"{where}: attributes {diff}: {[da.get(k) for k in diff]} vs {[db.get(k) for k in diff]}"
    if a[2] != b[2]:
        return f"{where}: text {a[2]!r} vs {b[2]!r}"
    if len(a[3]) != len(b[3]):
        return f"{where}: {len(a[3])} vs {len(b[3])} children"
    for i, (x, y) in enumerate(zip(a[3], b[3])):
        if x != y:
            ident = dict(x[1]).get("id", "")
            return first_difference(x, y, f"{where}/{x[0]}[{i}]{'#' + ident if ident else ''}")
    return None


def main():
    args = sys.argv[1:]
    ignore_ids = "--ignore-page-ids" in args
    args = [a for a in args if a != "--ignore-page-ids"]
    if len(args) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    a, b = pages(args[0]), pages(args[1])
    if len(a) != len(b):
        print(f"{len(a)} vs {len(b)} pages")
        return 1
    for i, (pa, pb) in enumerate(zip(a, b)):
        if pa[0] != pb[0]:
            print(f"page {i + 1}: name {pa[0]!r} vs {pb[0]!r}")
            return 1
        if not ignore_ids and pa[1] != pb[1]:
            print(f"page {i + 1}: id {pa[1]!r} vs {pb[1]!r}")
            return 1
        if pa[2] != pb[2]:
            print(f"page {i + 1}: {first_difference(pa[2], pb[2])}")
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
