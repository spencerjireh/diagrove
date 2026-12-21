# Round-trip judging files

Files a `.drawio` exporter is scored on (docs/specs/12-evals.md, E1 and E2, "Round-trip
harness"). Each is built so that a careless import-then-export loses something:
`manifest.tsv` says, per file, what must survive. The `real-` files are whole diagrams
of the kinds people draw.

They were written from the file format and from how real draw.io behaves, by a session
that did not build the exporter and did not read Diagrove's importer to decide what to
include. Whoever builds or fixes the exporter does not add, edit or delete files here
and does not tune the exporter against individual files; a wrong file or reference is
reported and fixed by someone who is not working on the exporter (EV1).

Every file is written from scratch with invented content. The images are data URIs
generated for this directory. No stencil, icon or template data (01-licensing, R3, R4).

## What is here

| Prefix | Files | Built to lose |
|---|---|---|
| `mxfile-`, `model-`, `diagram-` | 12 | Attributes of `mxfile`, `mxGraphModel` and `diagram`: all of them, none of them, non-default values, unknown ones; a bare `mxGraphModel` root |
| `pages-` | 14 | Plain, compressed and mixed pages; names with entities, non-ASCII text, only spaces; duplicate names; empty pages; odd page ids; a padded payload |
| `wrapper-` | 15 | `UserObject` and `object`: custom properties and their order, placeholders, links, tooltips, tags, wrapped edges, layers and the root cell, a wrapper used as a group, extra child elements, a wrapper with another tag name |
| `value-` | 19 | Labels: HTML as written, entities at both levels, newlines and tabs, leading and trailing spaces, CDATA-looking text, emoji and CJK, unusual characters, percent signs, script-like markup, a 60 kB label, empty against absent |
| `style-` | 16 | Style strings: unknown and duplicate keys, empty segments, missing and present final separator, bare tokens, values containing `=`, encoded characters, whitespace, key order, value spellings, a 6 kB style |
| `geom-` | 14 | Geometry: relative coordinates, offsets, source and target points, waypoints, alternate bounds, negative, fractional and very large numbers, number spellings, missing and partial geometry, unknown attributes |
| `edge-` | 5 | Edge label child cells, dangling terminals, edges on edges, self-loops, terminal order, edges in groups |
| `order-`, `layers-`, `groups-`, `containers-`, `cells-` | 13 | Document order, parents written after children, layers (locked, hidden, wrapped, empty), nested groups, collapsed containers, cells that are neither vertex nor edge, root cells with other ids |
| `unknown-` | 8 | Unknown attributes and elements at every level, foreign namespaces, comments, processing instructions, text and CDATA in unknown elements |
| `ids-` | 8 | Ids that are numeric, differ by leading zeros or case, are long, contain punctuation or non-ASCII text, or are missing |
| `image-` | 4 | Data-URI images in styles and in HTML labels |
| `format-` | 9 | Lexical forms a reader must accept and a writer need not keep: one line, CRLF and tabs, apostrophe quoting, explicit end tags, a byte-order mark, character references, attribute order |
| `real-` | 13 | Whole diagrams: flowchart, organisation chart, network, ER tables, kanban board, state machine, architecture, mind map, sequence diagram, class diagram, floor plan, timeline, a five-page notebook |

The `format-` files differ from the rest: what they vary is spelling, which the
equivalence does not require an exporter to keep. They are here because an importer
that mishandles one of them loses the content.

## References

`X.ref.png` (and `X.pN.ref.png` for page N) is real draw.io's render of the file, made
with `scripts/reference/render.sh` and looked at when it was added. The round-trip
harness renders each converted file the same way and requires the same pixels.

The references of these files are not part of the viewer's judge tier:
`.no-viewer-parity` keeps `diagrove parity corpus/judge` and the scorecard's `judge`
row from measuring this directory, because many files here use fonts and scripts the
reference container resolves by fallback (see `../README.md`). `diagrove parity
corpus/judge/roundtrip` still measures them when named directly.

## Measuring

```bash
cargo run --release -p diagrove-cli -- roundtrip corpus/judge/roundtrip
```

uses the build's own `diagrove convert`. Another converter is named with `--converter`
(`{in}` and `{out}` stand for the paths), `--drawio` adds the comparison through real
draw.io (needs Docker), and `--seeded-losses` tests the harness itself:

```bash
cargo run --release -p diagrove-cli -- roundtrip corpus/judge/roundtrip --converter "cp {in} {out}"
```

```bash
cargo run --release -p diagrove-cli -- roundtrip corpus/judge/roundtrip --drawio
```

```bash
cargo run --release -p diagrove-cli -- roundtrip corpus/judge/roundtrip --seeded-losses
```
